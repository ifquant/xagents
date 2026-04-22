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

impl SchemaBundleShape {
    pub fn entries(self) -> impl Iterator<Item = &'static SchemaBundleContractEntry> {
        SchemaBundleContractEntry::all()
            .iter()
            .filter(move |entry| entry.shape() == self)
    }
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
    pub const fn entry(self) -> SchemaBundleContractEntry {
        match self {
            Self::ExecutionEvent => SchemaBundleContractEntry::EXECUTION_EVENT,
            Self::PlannerContextPacket => SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET,
            Self::SessionCompaction => SchemaBundleContractEntry::SESSION_COMPACTION,
            Self::SessionSnapshot => SchemaBundleContractEntry::SESSION_SNAPSHOT,
            Self::ToolCall => SchemaBundleContractEntry::TOOL_CALL,
            Self::ToolResult => SchemaBundleContractEntry::TOOL_RESULT,
        }
    }

    #[must_use]
    pub const fn shape(self) -> SchemaBundleShape {
        self.entry().shape
    }

    #[must_use]
    pub fn schema<'a>(self, bundle: &'a SchemaBundle) -> &'a Value {
        match self {
            Self::ExecutionEvent => &bundle.execution_event,
            Self::PlannerContextPacket => &bundle.planner_context_packet,
            Self::SessionCompaction => &bundle.session_compaction,
            Self::SessionSnapshot => &bundle.session_snapshot,
            Self::ToolCall => &bundle.tool_call,
            Self::ToolResult => &bundle.tool_result,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchemaBundleContractEntry {
    pub key: SchemaBundleKey,
    pub shape: SchemaBundleShape,
}

impl SchemaBundleContractEntry {
    pub const EXECUTION_EVENT: Self = Self {
        key: SchemaBundleKey::ExecutionEvent,
        shape: SchemaBundleShape::VariantOneOf,
    };

    pub const PLANNER_CONTEXT_PACKET: Self = Self {
        key: SchemaBundleKey::PlannerContextPacket,
        shape: SchemaBundleShape::Object,
    };

    pub const SESSION_COMPACTION: Self = Self {
        key: SchemaBundleKey::SessionCompaction,
        shape: SchemaBundleShape::Object,
    };

    pub const SESSION_SNAPSHOT: Self = Self {
        key: SchemaBundleKey::SessionSnapshot,
        shape: SchemaBundleShape::Object,
    };

    pub const TOOL_CALL: Self = Self {
        key: SchemaBundleKey::ToolCall,
        shape: SchemaBundleShape::Object,
    };

    pub const TOOL_RESULT: Self = Self {
        key: SchemaBundleKey::ToolResult,
        shape: SchemaBundleShape::Object,
    };

    #[must_use]
    pub fn all() -> &'static [Self] {
        &SCHEMA_BUNDLE_CONTRACT
    }

    #[must_use]
    pub fn named(key: &str) -> Option<Self> {
        match key {
            "execution_event" => Some(Self::EXECUTION_EVENT),
            "planner_context_packet" => Some(Self::PLANNER_CONTEXT_PACKET),
            "session_compaction" => Some(Self::SESSION_COMPACTION),
            "session_snapshot" => Some(Self::SESSION_SNAPSHOT),
            "tool_call" => Some(Self::TOOL_CALL),
            "tool_result" => Some(Self::TOOL_RESULT),
            _ => None,
        }
    }

    #[must_use]
    pub const fn key_str(self) -> &'static str {
        self.key.as_str()
    }

    #[must_use]
    pub const fn shape(self) -> SchemaBundleShape {
        self.shape
    }

    #[must_use]
    pub fn schema<'a>(self, bundle: &'a SchemaBundle) -> &'a Value {
        self.key.schema(bundle)
    }

    #[must_use]
    pub fn schema_object<'a>(self, bundle: &'a SchemaBundle) -> &'a Map<String, Value> {
        self.schema(bundle)
            .as_object()
            .expect("schema bundle entry should serialize as object")
    }

    #[must_use]
    pub fn variant_schema<'a>(self, bundle: &'a SchemaBundle) -> Option<&'a Value> {
        (self.shape() == SchemaBundleShape::VariantOneOf).then_some(self.schema(bundle))
    }

    #[must_use]
    pub fn variant_schema_variants<'a>(self, bundle: &'a SchemaBundle) -> Option<&'a [Value]> {
        self.variant_schema(bundle)?
            .get("oneOf")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
    }

    #[must_use]
    pub fn variant_schema_properties<'a>(
        self,
        bundle: &'a SchemaBundle,
        variant_name: &str,
    ) -> Option<&'a Map<String, Value>> {
        self.variant_schema_variants(bundle)?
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

    #[must_use]
    pub fn object_schema<'a>(self, bundle: &'a SchemaBundle) -> Option<&'a Value> {
        (self.shape() == SchemaBundleShape::Object).then_some(self.schema(bundle))
    }

    #[must_use]
    pub fn object_schema_properties<'a>(
        self,
        bundle: &'a SchemaBundle,
    ) -> Option<&'a Map<String, Value>> {
        self.object_schema(bundle)?
            .get("properties")
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_type<'a>(self, bundle: &'a SchemaBundle) -> Option<&'a str> {
        self.object_schema(bundle)?
            .get("type")
            .and_then(serde_json::Value::as_str)
    }

    #[must_use]
    pub fn object_schema_definition<'a>(
        self,
        bundle: &'a SchemaBundle,
        definition: &str,
    ) -> Option<&'a Map<String, Value>> {
        self.object_schema(bundle)?
            .get("definitions")
            .and_then(serde_json::Value::as_object)?
            .get(definition)
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_definition_properties<'a>(
        self,
        bundle: &'a SchemaBundle,
        definition: &str,
    ) -> Option<&'a Map<String, Value>> {
        self.object_schema_definition(bundle, definition)?
            .get("properties")
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_definition_enum_values<'a>(
        self,
        bundle: &'a SchemaBundle,
        definition: &str,
    ) -> Option<&'a [Value]> {
        self.object_schema_definition(bundle, definition)?
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
    }
}

pub const SCHEMA_BUNDLE_CONTRACT: [SchemaBundleContractEntry; 6] = [
    SchemaBundleContractEntry::EXECUTION_EVENT,
    SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET,
    SchemaBundleContractEntry::SESSION_COMPACTION,
    SchemaBundleContractEntry::SESSION_SNAPSHOT,
    SchemaBundleContractEntry::TOOL_CALL,
    SchemaBundleContractEntry::TOOL_RESULT,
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

impl SchemaBundle {}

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
        for entry in SchemaBundleContractEntry::all() {
            let _ = entry.schema(&bundle);
            let _ = entry.schema_object(&bundle);
        }
    }

    #[test]
    fn schema_bundle_lookup_helpers_follow_top_level_contract() {
        let bundle = export_schema_bundle();
        let planner_context = SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET;
        let execution_event = SchemaBundleContractEntry::EXECUTION_EVENT;

        for entry in SchemaBundleContractEntry::all() {
            let _ = entry.schema(&bundle);
        }
        for entry in SchemaBundleShape::VariantOneOf.entries() {
            assert!(
                entry.variant_schema(&bundle).is_some(),
                "missing variant bundle schema: {}",
                entry.key_str()
            );
            assert!(
                entry.variant_schema_variants(&bundle).is_some(),
                "missing variant schema variants: {}",
                entry.key_str()
            );
        }
        for entry in SchemaBundleShape::Object.entries() {
            assert!(
                entry.object_schema(&bundle).is_some(),
                "missing object bundle schema: {}",
                entry.key_str()
            );
        }
        assert!(planner_context.variant_schema_variants(&bundle).is_none());
        assert!(planner_context.variant_schema(&bundle).is_none());
        assert!(execution_event.object_schema(&bundle).is_none());
        assert_eq!(SchemaBundleContractEntry::named("missing_schema"), None);
    }

    #[test]
    fn schema_bundle_shape_contract_matches_top_level_keys() {
        let variant_entries: Vec<_> = SchemaBundleShape::VariantOneOf.entries().copied().collect();
        let object_entries: Vec<_> = SchemaBundleShape::Object.entries().copied().collect();

        assert_eq!(
            variant_entries,
            vec![SchemaBundleContractEntry::EXECUTION_EVENT]
        );
        assert_eq!(
            object_entries,
            vec![
                SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET,
                SchemaBundleContractEntry::SESSION_COMPACTION,
                SchemaBundleContractEntry::SESSION_SNAPSHOT,
                SchemaBundleContractEntry::TOOL_CALL,
                SchemaBundleContractEntry::TOOL_RESULT,
            ]
        );
        assert_eq!(
            SchemaBundleKey::ExecutionEvent.shape(),
            SchemaBundleShape::VariantOneOf
        );
        assert_eq!(
            SchemaBundleKey::ExecutionEvent.entry(),
            SchemaBundleContractEntry::EXECUTION_EVENT
        );
        assert_eq!(
            SchemaBundleContractEntry::EXECUTION_EVENT.shape(),
            SchemaBundleShape::VariantOneOf
        );
        assert_eq!(SchemaBundleKey::ToolCall.shape(), SchemaBundleShape::Object);
        assert_eq!(
            SchemaBundleKey::ToolCall.entry(),
            SchemaBundleContractEntry::TOOL_CALL
        );
        assert_eq!(
            SchemaBundleContractEntry::TOOL_CALL.shape(),
            SchemaBundleShape::Object
        );
        assert_eq!(SchemaBundleContractEntry::named("missing_schema"), None);
        assert_eq!(
            SchemaBundleKey::ToolResult.shape(),
            SchemaBundleShape::Object
        );
    }

    #[test]
    fn schema_bundle_entry_named_returns_contract_entry_constants() {
        assert_eq!(
            SchemaBundleContractEntry::named("execution_event"),
            Some(SchemaBundleContractEntry::EXECUTION_EVENT)
        );
        assert_eq!(
            SchemaBundleContractEntry::named("planner_context_packet"),
            Some(SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET)
        );
        assert_eq!(
            SchemaBundleContractEntry::named("session_compaction"),
            Some(SchemaBundleContractEntry::SESSION_COMPACTION)
        );
        assert_eq!(
            SchemaBundleContractEntry::named("session_snapshot"),
            Some(SchemaBundleContractEntry::SESSION_SNAPSHOT)
        );
        assert_eq!(
            SchemaBundleContractEntry::named("tool_call"),
            Some(SchemaBundleContractEntry::TOOL_CALL)
        );
        assert_eq!(
            SchemaBundleContractEntry::named("tool_result"),
            Some(SchemaBundleContractEntry::TOOL_RESULT)
        );
    }

    #[test]
    fn schema_bundle_exposes_expected_top_level_schema_shapes() {
        let bundle = export_schema_bundle();
        for entry in SchemaBundleContractEntry::all() {
            match entry.shape() {
                SchemaBundleShape::VariantOneOf => {
                    let _ = entry.schema_object(&bundle);
                    assert!(
                        entry.variant_schema_variants(&bundle).is_some(),
                        "expected oneOf schema shape for {}",
                        entry.key_str()
                    );
                }
                SchemaBundleShape::Object => {
                    assert_eq!(
                        entry.object_schema_type(&bundle),
                        Some("object"),
                        "expected object schema type for {}",
                        entry.key_str()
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
            SchemaBundleContractEntry::all()
                .iter()
                .map(|entry| entry.key_str())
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

        for key in SchemaBundleContractEntry::all()
            .iter()
            .map(|entry| entry.key_str())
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
            SchemaBundleContractEntry::all()
                .iter()
                .map(|entry| entry.key_str())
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
            SchemaBundleContractEntry::all()
                .iter()
                .map(|entry| entry.key_str())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn planner_context_packet_schema_exposes_resume_and_budget_fields() {
        let bundle = export_schema_bundle();
        let planner_context = SchemaBundleContractEntry::PLANNER_CONTEXT_PACKET;
        let properties = planner_context
            .object_schema_properties(&bundle)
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
        let session_compaction = SchemaBundleContractEntry::SESSION_COMPACTION;
        let properties = session_compaction
            .object_schema_properties(&bundle)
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
        let session_snapshot = SchemaBundleContractEntry::SESSION_SNAPSHOT;
        let properties = session_snapshot
            .object_schema_properties(&bundle)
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
        let tool_call = SchemaBundleContractEntry::TOOL_CALL;
        let properties = tool_call
            .object_schema_properties(&bundle)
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
        let tool_result = SchemaBundleContractEntry::TOOL_RESULT;
        let properties = tool_result
            .object_schema_properties(&bundle)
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
        let tool_result = SchemaBundleContractEntry::TOOL_RESULT;
        let error_schema = tool_result
            .object_schema_definition_properties(&bundle, "ToolError")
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
        let tool_result = SchemaBundleContractEntry::TOOL_RESULT;
        let error_kind_enum = tool_result
            .object_schema_definition_enum_values(&bundle, "ToolErrorKind")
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
        let execution_event = SchemaBundleContractEntry::EXECUTION_EVENT;
        for key in [
            "observation",
            "control_plane_budget",
            "non_consuming_resumed",
        ] {
            assert!(
                execution_event
                    .variant_schema_properties(&bundle, "CoordinatorObservationRecorded")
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
                execution_event
                    .variant_schema_properties(&bundle, "TaskQueueRecorded")
                    .is_some_and(|properties| properties.contains_key(key)),
                "missing TaskQueueRecorded schema key: {key}"
            );
        }

        for key in ["call_id", "result"] {
            assert!(
                execution_event
                    .variant_schema_properties(&bundle, "ToolCallCompleted")
                    .is_some_and(|properties| properties.contains_key(key)),
                "missing ToolCallCompleted schema key: {key}"
            );
        }
    }
}
