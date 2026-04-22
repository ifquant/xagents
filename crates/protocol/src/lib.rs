use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use xagents_core::{
    ExecutionEvent, PlannerContextPacket, SessionCompaction, SessionSnapshot, ToolCall, ToolResult,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchemaBundleShape {
    VariantOneOf,
    Object,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum SchemaBundleKey {
    ExecutionEvent,
    PlannerContextPacket,
    SessionCompaction,
    SessionSnapshot,
    ToolCall,
    ToolResult,
}

impl SchemaBundleKey {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExecutionEvent => "execution_event",
            Self::PlannerContextPacket => "planner_context_packet",
            Self::SessionCompaction => "session_compaction",
            Self::SessionSnapshot => "session_snapshot",
            Self::ToolCall => "tool_call",
            Self::ToolResult => "tool_result",
        }
    }

    #[must_use]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "execution_event" => Some(Self::ExecutionEvent),
            "planner_context_packet" => Some(Self::PlannerContextPacket),
            "session_compaction" => Some(Self::SessionCompaction),
            "session_snapshot" => Some(Self::SessionSnapshot),
            "tool_call" => Some(Self::ToolCall),
            "tool_result" => Some(Self::ToolResult),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchemaBundleContractEntry {
    pub key: SchemaBundleKey,
    pub shape: SchemaBundleShape,
}

pub const SCHEMA_BUNDLE_CONTRACT: [SchemaBundleContractEntry; 6] = [
    SchemaBundleContractEntry {
        key: SchemaBundleKey::ExecutionEvent,
        shape: SchemaBundleShape::VariantOneOf,
    },
    SchemaBundleContractEntry {
        key: SchemaBundleKey::PlannerContextPacket,
        shape: SchemaBundleShape::Object,
    },
    SchemaBundleContractEntry {
        key: SchemaBundleKey::SessionCompaction,
        shape: SchemaBundleShape::Object,
    },
    SchemaBundleContractEntry {
        key: SchemaBundleKey::SessionSnapshot,
        shape: SchemaBundleShape::Object,
    },
    SchemaBundleContractEntry {
        key: SchemaBundleKey::ToolCall,
        shape: SchemaBundleShape::Object,
    },
    SchemaBundleContractEntry {
        key: SchemaBundleKey::ToolResult,
        shape: SchemaBundleShape::Object,
    },
];

/// Top-level JSON schema bundle exported by the protocol layer.
///
/// Current top-level members are:
/// - `execution_event`
/// - `planner_context_packet`
/// - `tool_call`
/// - `tool_result`
/// - `session_snapshot`
/// - `session_compaction`
///
/// `execution_event` exports a variant-oriented schema via `oneOf`; the other
/// top-level members export object schemas.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SchemaBundle {
    pub execution_event: Value,
    pub planner_context_packet: Value,
    pub tool_call: Value,
    pub tool_result: Value,
    pub session_snapshot: Value,
    pub session_compaction: Value,
}

impl SchemaBundle {
    #[must_use]
    pub fn entries() -> &'static [SchemaBundleContractEntry] {
        &SCHEMA_BUNDLE_CONTRACT
    }

    #[must_use]
    pub fn entry(key: SchemaBundleKey) -> &'static SchemaBundleContractEntry {
        Self::entries()
            .iter()
            .find(|entry| entry.key == key)
            .unwrap_or_else(|| panic!("missing schema bundle entry: {}", key.as_str()))
    }

    #[must_use]
    pub fn entry_named(key: &str) -> Option<&'static SchemaBundleContractEntry> {
        let key = SchemaBundleKey::from_str(key)?;
        Some(Self::entry(key))
    }

    pub fn entries_for_shape(
        shape: SchemaBundleShape,
    ) -> impl Iterator<Item = &'static SchemaBundleContractEntry> {
        Self::entries()
            .iter()
            .filter(move |entry| entry.shape == shape)
    }

    #[must_use]
    pub fn schema_for_entry(&self, entry: &SchemaBundleContractEntry) -> Option<&Value> {
        match entry.key {
            SchemaBundleKey::ExecutionEvent => Some(&self.execution_event),
            SchemaBundleKey::PlannerContextPacket => Some(&self.planner_context_packet),
            SchemaBundleKey::ToolCall => Some(&self.tool_call),
            SchemaBundleKey::ToolResult => Some(&self.tool_result),
            SchemaBundleKey::SessionSnapshot => Some(&self.session_snapshot),
            SchemaBundleKey::SessionCompaction => Some(&self.session_compaction),
        }
    }

    #[must_use]
    pub fn variant_schema_for_entry(&self, entry: &SchemaBundleContractEntry) -> Option<&Value> {
        (entry.shape == SchemaBundleShape::VariantOneOf)
            .then(|| self.schema_for_entry(entry))
            .flatten()
    }

    #[must_use]
    pub fn object_schema_for_entry(&self, entry: &SchemaBundleContractEntry) -> Option<&Value> {
        (entry.shape == SchemaBundleShape::Object)
            .then(|| self.schema_for_entry(entry))
            .flatten()
    }

    #[must_use]
    pub fn schema_object_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
    ) -> Option<&Map<String, Value>> {
        self.schema_for_entry(entry)
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn variant_schema_variants_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
    ) -> Option<&[Value]> {
        self.variant_schema_for_entry(entry)?
            .get("oneOf")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
    }

    #[must_use]
    pub fn object_schema_properties_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
    ) -> Option<&Map<String, Value>> {
        self.object_schema_for_entry(entry)?
            .get("properties")
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_type_for_entry(&self, entry: &SchemaBundleContractEntry) -> Option<&str> {
        self.object_schema_for_entry(entry)?
            .get("type")
            .and_then(serde_json::Value::as_str)
    }

    #[must_use]
    pub fn object_schema_definition_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
        definition: &str,
    ) -> Option<&Map<String, Value>> {
        self.object_schema_for_entry(entry)?
            .get("definitions")
            .and_then(serde_json::Value::as_object)?
            .get(definition)
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_definition_properties_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
        definition: &str,
    ) -> Option<&Map<String, Value>> {
        self.object_schema_definition_for_entry(entry, definition)?
            .get("properties")
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_definition_enum_values_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
        definition: &str,
    ) -> Option<&[Value]> {
        self.object_schema_definition_for_entry(entry, definition)?
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
    }

    #[must_use]
    pub fn variant_schema_properties_for_entry(
        &self,
        entry: &SchemaBundleContractEntry,
        variant_name: &str,
    ) -> Option<&Map<String, Value>> {
        self.variant_schema_variants_for_entry(entry)?
            .iter()
            .find_map(|variant| {
                variant
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                    .and_then(|properties| properties.get(variant_name))
                    .and_then(|inner| inner.get("properties"))
                    .and_then(serde_json::Value::as_object)
            })
    }
}

/// Export the current protocol schema bundle as JSON values ready for CLI output.
///
/// This is the source of truth consumed by `xagents-cli schema`.
#[must_use]
pub fn export_schema_bundle() -> SchemaBundle {
    SchemaBundle {
        execution_event: serde_json::to_value(schema_for!(ExecutionEvent)).expect("schema"),
        planner_context_packet: serde_json::to_value(schema_for!(PlannerContextPacket))
            .expect("schema"),
        tool_call: serde_json::to_value(schema_for!(ToolCall)).expect("schema"),
        tool_result: serde_json::to_value(schema_for!(ToolResult)).expect("schema"),
        session_snapshot: serde_json::to_value(schema_for!(SessionSnapshot)).expect("schema"),
        session_compaction: serde_json::to_value(schema_for!(SessionCompaction)).expect("schema"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_bundle_contains_all_exported_schemas() {
        let bundle = export_schema_bundle();
        for entry in SchemaBundle::entries() {
            assert!(
                bundle.schema_for_entry(entry).is_some(),
                "missing bundle schema: {}",
                entry.key.as_str()
            );
            assert!(
                bundle.schema_object_for_entry(entry).is_some(),
                "bundle schema should serialize as object: {}",
                entry.key.as_str()
            );
        }
    }

    #[test]
    fn schema_bundle_lookup_helpers_follow_top_level_contract() {
        let bundle = export_schema_bundle();
        let planner_context = SchemaBundle::entry(SchemaBundleKey::PlannerContextPacket);
        let execution_event = SchemaBundle::entry(SchemaBundleKey::ExecutionEvent);

        for entry in SchemaBundle::entries() {
            assert!(
                bundle.schema_for_entry(entry).is_some(),
                "missing bundle schema: {}",
                entry.key.as_str()
            );
        }
        for entry in SchemaBundle::entries_for_shape(SchemaBundleShape::VariantOneOf) {
            assert!(
                bundle.variant_schema_for_entry(entry).is_some(),
                "missing variant bundle schema: {}",
                entry.key.as_str()
            );
            assert!(
                bundle.variant_schema_variants_for_entry(entry).is_some(),
                "missing variant schema variants: {}",
                entry.key.as_str()
            );
        }
        for entry in SchemaBundle::entries_for_shape(SchemaBundleShape::Object) {
            assert!(
                bundle.object_schema_for_entry(entry).is_some(),
                "missing object bundle schema: {}",
                entry.key.as_str()
            );
        }
        assert!(
            bundle
                .variant_schema_variants_for_entry(planner_context)
                .is_none()
        );
        assert!(bundle.variant_schema_for_entry(planner_context).is_none());
        assert!(bundle.object_schema_for_entry(execution_event).is_none());
        assert_eq!(SchemaBundle::entry_named("missing_schema"), None);
    }

    #[test]
    fn schema_bundle_shape_contract_matches_top_level_keys() {
        let variant_entries: Vec<_> =
            SchemaBundle::entries_for_shape(SchemaBundleShape::VariantOneOf).collect();
        let object_entries: Vec<_> =
            SchemaBundle::entries_for_shape(SchemaBundleShape::Object).collect();

        assert_eq!(
            variant_entries,
            vec![SchemaBundle::entry(SchemaBundleKey::ExecutionEvent)]
        );
        assert_eq!(
            object_entries,
            vec![
                SchemaBundle::entry(SchemaBundleKey::PlannerContextPacket),
                SchemaBundle::entry(SchemaBundleKey::SessionCompaction),
                SchemaBundle::entry(SchemaBundleKey::SessionSnapshot),
                SchemaBundle::entry(SchemaBundleKey::ToolCall),
                SchemaBundle::entry(SchemaBundleKey::ToolResult),
            ]
        );
        assert_eq!(
            SchemaBundle::entry(SchemaBundleKey::ExecutionEvent).shape,
            SchemaBundleShape::VariantOneOf
        );
        assert_eq!(
            SchemaBundle::entry(SchemaBundleKey::ToolCall).shape,
            SchemaBundleShape::Object
        );
        assert_eq!(SchemaBundle::entry_named("missing_schema"), None);
        assert_eq!(
            SchemaBundle::entry(SchemaBundleKey::ToolResult).shape,
            SchemaBundleShape::Object
        );
    }

    #[test]
    fn schema_bundle_exposes_expected_top_level_schema_shapes() {
        let bundle = export_schema_bundle();
        for entry in SchemaBundle::entries() {
            match entry.shape {
                SchemaBundleShape::VariantOneOf => {
                    assert!(
                        bundle.schema_object_for_entry(entry).is_some(),
                        "missing variant schema for {}",
                        entry.key.as_str()
                    );
                    assert!(
                        bundle.variant_schema_variants_for_entry(entry).is_some(),
                        "expected oneOf schema shape for {}",
                        entry.key.as_str()
                    );
                }
                SchemaBundleShape::Object => {
                    assert_eq!(
                        bundle.object_schema_type_for_entry(entry),
                        Some("object"),
                        "expected object schema type for {}",
                        entry.key.as_str()
                    );
                }
            }
        }
    }

    #[test]
    fn schema_bundle_serializes_expected_top_level_keys() {
        let bundle = export_schema_bundle();
        let value = serde_json::to_value(bundle).expect("schema bundle serializes");
        let object = value.as_object().expect("schema bundle object");
        let mut keys: Vec<_> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();

        assert_eq!(
            keys,
            SchemaBundle::entries()
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn schema_bundle_schema_exposes_all_exported_schema_properties() {
        let schema = serde_json::to_value(schema_for!(SchemaBundle)).expect("schema bundle schema");
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("schema bundle schema properties");

        for key in SchemaBundle::entries()
            .iter()
            .map(|entry| entry.key.as_str())
        {
            assert!(
                properties.contains_key(key),
                "missing schema bundle property: {key}"
            );
        }
    }

    #[test]
    fn schema_bundle_schema_has_expected_top_level_property_set() {
        let schema = serde_json::to_value(schema_for!(SchemaBundle)).expect("schema bundle schema");
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("schema bundle schema properties");
        let mut keys: Vec<_> = properties.keys().map(String::as_str).collect();
        keys.sort_unstable();

        assert_eq!(
            keys,
            SchemaBundle::entries()
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn schema_bundle_schema_requires_all_exported_schema_properties() {
        let schema = serde_json::to_value(schema_for!(SchemaBundle)).expect("schema bundle schema");
        let required = schema
            .get("required")
            .and_then(serde_json::Value::as_array)
            .expect("schema bundle required properties");
        let mut values: Vec<_> = required
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        values.sort_unstable();

        assert_eq!(
            values,
            SchemaBundle::entries()
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn planner_context_packet_schema_exposes_resume_and_budget_fields() {
        let bundle = export_schema_bundle();
        let planner_context = SchemaBundle::entry(SchemaBundleKey::PlannerContextPacket);
        let properties = bundle
            .object_schema_properties_for_entry(planner_context)
            .expect("planner context schema properties");

        for key in [
            "request",
            "observation",
            "memory_packet",
            "control_plane_budget",
            "dominant_resume_stop_reason",
            "resumed_append_state",
        ] {
            assert!(
                properties.contains_key(key),
                "missing planner context schema key: {key}"
            );
        }
    }

    #[test]
    fn session_compaction_schema_exposes_summary_and_memory_packet_fields() {
        let bundle = export_schema_bundle();
        let session_compaction = SchemaBundle::entry(SchemaBundleKey::SessionCompaction);
        let properties = bundle
            .object_schema_properties_for_entry(session_compaction)
            .expect("session compaction schema properties");

        for key in [
            "session_id",
            "seq",
            "source_event_count",
            "active_events_from_seq",
            "turns_compacted",
            "summary",
            "memory_packet",
        ] {
            assert!(
                properties.contains_key(key),
                "missing session compaction schema key: {key}"
            );
        }
    }

    #[test]
    fn session_snapshot_schema_exposes_resume_recovery_fields() {
        let bundle = export_schema_bundle();
        let session_snapshot = SchemaBundle::entry(SchemaBundleKey::SessionSnapshot);
        let properties = bundle
            .object_schema_properties_for_entry(session_snapshot)
            .expect("session snapshot schema properties");

        for key in [
            "session_id",
            "task_id",
            "seq",
            "turns_completed",
            "last_compaction_seq",
            "state",
            "final_output",
            "events_written",
        ] {
            assert!(
                properties.contains_key(key),
                "missing session snapshot schema key: {key}"
            );
        }
    }

    #[test]
    fn tool_call_schema_exposes_invocation_fields() {
        let bundle = export_schema_bundle();
        let tool_call = SchemaBundle::entry(SchemaBundleKey::ToolCall);
        let properties = bundle
            .object_schema_properties_for_entry(tool_call)
            .expect("tool call schema properties");

        for key in ["id", "tool_name", "arguments", "requested_by"] {
            assert!(
                properties.contains_key(key),
                "missing tool call schema key: {key}"
            );
        }
    }

    #[test]
    fn tool_result_schema_exposes_result_fields() {
        let bundle = export_schema_bundle();
        let tool_result = SchemaBundle::entry(SchemaBundleKey::ToolResult);
        let properties = bundle
            .object_schema_properties_for_entry(tool_result)
            .expect("tool result schema properties");

        for key in ["success", "output", "error"] {
            assert!(
                properties.contains_key(key),
                "missing tool result schema key: {key}"
            );
        }
    }

    #[test]
    fn tool_result_schema_exposes_nested_error_fields() {
        let bundle = export_schema_bundle();
        let tool_result = SchemaBundle::entry(SchemaBundleKey::ToolResult);
        let error_schema = bundle
            .object_schema_definition_properties_for_entry(tool_result, "ToolError")
            .expect("tool result error schema properties");

        for key in ["kind", "message"] {
            assert!(
                error_schema.contains_key(key),
                "missing tool result error schema key: {key}"
            );
        }
    }

    #[test]
    fn tool_result_schema_exposes_error_kind_enum_values() {
        let bundle = export_schema_bundle();
        let tool_result = SchemaBundle::entry(SchemaBundleKey::ToolResult);
        let error_kind_enum = bundle
            .object_schema_definition_enum_values_for_entry(tool_result, "ToolErrorKind")
            .expect("tool error kind enum");
        let values: Vec<_> = error_kind_enum
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();

        assert_eq!(
            values,
            vec![
                "Validation",
                "PermissionDenied",
                "ExecutionFailed",
                "Timeout",
                "Cancelled",
                "NotImplemented",
            ]
        );
    }

    #[test]
    fn execution_event_schema_exposes_planning_and_tool_fields() {
        let bundle = export_schema_bundle();
        let execution_event = SchemaBundle::entry(SchemaBundleKey::ExecutionEvent);
        for key in [
            "observation",
            "control_plane_budget",
            "non_consuming_resumed",
        ] {
            assert!(
                bundle
                    .variant_schema_properties_for_entry(
                        execution_event,
                        "CoordinatorObservationRecorded",
                    )
                    .is_some_and(|properties| properties.contains_key(key)),
                "missing CoordinatorObservationRecorded schema key: {key}"
            );
        }

        for key in [
            "queue_update_action",
            "resume_confirmation_source",
            "resume_stop_reason",
        ] {
            assert!(
                bundle
                    .variant_schema_properties_for_entry(execution_event, "TaskQueueRecorded")
                    .is_some_and(|properties| properties.contains_key(key)),
                "missing TaskQueueRecorded schema key: {key}"
            );
        }

        for key in ["call_id", "result"] {
            assert!(
                bundle
                    .variant_schema_properties_for_entry(execution_event, "ToolCallCompleted")
                    .is_some_and(|properties| properties.contains_key(key)),
                "missing ToolCallCompleted schema key: {key}"
            );
        }
    }
}
