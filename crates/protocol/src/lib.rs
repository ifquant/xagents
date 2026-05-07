use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use xagents_core::{
    ExecutionEvent, PlannerContextPacket, RemoteControlCancelEnvelope,
    RemoteControlRequestEnvelope, RemoteControlRequestRecord, RemoteControlResponseEnvelope,
    RemoteControlSessionSnapshot, RemoteManagerBridgeInboundMessage,
    RemoteManagerBridgeOutboundMessage, SessionCompaction, SessionSnapshot, ToolCall, ToolResult,
};

#[derive(Clone, Copy, Debug)]
pub struct SchemaBundleContractEntry {
    key: &'static str,
    is_variant: bool,
    schema_accessor: for<'a> fn(&'a SchemaBundle) -> &'a Value,
}

impl PartialEq for SchemaBundleContractEntry {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.is_variant == other.is_variant
    }
}

impl Eq for SchemaBundleContractEntry {}

impl SchemaBundleContractEntry {
    #[must_use]
    pub const fn key_str(self) -> &'static str {
        self.key
    }

    #[must_use]
    pub const fn is_variant(self) -> bool {
        self.is_variant
    }

    #[must_use]
    pub fn schema<'a>(self, bundle: &'a SchemaBundle) -> &'a Value {
        (self.schema_accessor)(bundle)
    }

    #[must_use]
    pub fn variant_schema_variants<'a>(self, bundle: &'a SchemaBundle) -> Option<&'a [Value]> {
        self.is_variant()
            .then_some(self.schema(bundle))?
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
    pub fn object_schema_properties<'a>(
        self,
        bundle: &'a SchemaBundle,
    ) -> Option<&'a Map<String, Value>> {
        (!self.is_variant())
            .then_some(self.schema(bundle))?
            .get("properties")
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_type<'a>(self, bundle: &'a SchemaBundle) -> Option<&'a str> {
        (!self.is_variant())
            .then_some(self.schema(bundle))?
            .get("type")
            .and_then(serde_json::Value::as_str)
    }

    #[must_use]
    pub fn object_schema_definition_properties<'a>(
        self,
        bundle: &'a SchemaBundle,
        definition: &str,
    ) -> Option<&'a Map<String, Value>> {
        (!self.is_variant())
            .then_some(self.schema(bundle))?
            .get("definitions")
            .and_then(serde_json::Value::as_object)?
            .get(definition)
            .and_then(serde_json::Value::as_object)?
            .get("properties")
            .and_then(serde_json::Value::as_object)
    }

    #[must_use]
    pub fn object_schema_definition_enum_values<'a>(
        self,
        bundle: &'a SchemaBundle,
        definition: &str,
    ) -> Option<&'a [Value]> {
        (!self.is_variant())
            .then_some(self.schema(bundle))?
            .get("definitions")
            .and_then(serde_json::Value::as_object)?
            .get(definition)
            .and_then(serde_json::Value::as_object)?
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .map(Vec::as_slice)
    }
}

pub const SCHEMA_BUNDLE_CONTRACT: [SchemaBundleContractEntry; 13] = [
    SchemaBundleContractEntry {
        key: "execution_event",
        is_variant: true,
        schema_accessor: |bundle| &bundle.execution_event,
    },
    SchemaBundleContractEntry {
        key: "planner_context_packet",
        is_variant: false,
        schema_accessor: |bundle| &bundle.planner_context_packet,
    },
    SchemaBundleContractEntry {
        key: "session_compaction",
        is_variant: false,
        schema_accessor: |bundle| &bundle.session_compaction,
    },
    SchemaBundleContractEntry {
        key: "session_snapshot",
        is_variant: false,
        schema_accessor: |bundle| &bundle.session_snapshot,
    },
    SchemaBundleContractEntry {
        key: "tool_call",
        is_variant: false,
        schema_accessor: |bundle| &bundle.tool_call,
    },
    SchemaBundleContractEntry {
        key: "tool_result",
        is_variant: false,
        schema_accessor: |bundle| &bundle.tool_result,
    },
    SchemaBundleContractEntry {
        key: "remote_control_request_envelope",
        is_variant: false,
        schema_accessor: |bundle| &bundle.remote_control_request_envelope,
    },
    SchemaBundleContractEntry {
        key: "remote_control_response_envelope",
        is_variant: false,
        schema_accessor: |bundle| &bundle.remote_control_response_envelope,
    },
    SchemaBundleContractEntry {
        key: "remote_control_cancel_envelope",
        is_variant: false,
        schema_accessor: |bundle| &bundle.remote_control_cancel_envelope,
    },
    SchemaBundleContractEntry {
        key: "remote_control_request_record",
        is_variant: false,
        schema_accessor: |bundle| &bundle.remote_control_request_record,
    },
    SchemaBundleContractEntry {
        key: "remote_control_session_snapshot",
        is_variant: false,
        schema_accessor: |bundle| &bundle.remote_control_session_snapshot,
    },
    SchemaBundleContractEntry {
        key: "remote_manager_bridge_inbound_message",
        is_variant: true,
        schema_accessor: |bundle| &bundle.remote_manager_bridge_inbound_message,
    },
    SchemaBundleContractEntry {
        key: "remote_manager_bridge_outbound_message",
        is_variant: true,
        schema_accessor: |bundle| &bundle.remote_manager_bridge_outbound_message,
    },
];

/// Top-level JSON schema bundle exported by the protocol layer.
///
/// Current top-level members are:
/// - `execution_event`
/// - `planner_context_packet`
/// - `session_compaction`
/// - `session_snapshot`
/// - `tool_call`
/// - `tool_result`
/// - `remote_control_request_envelope`
/// - `remote_control_response_envelope`
/// - `remote_control_cancel_envelope`
/// - `remote_control_request_record`
/// - `remote_control_session_snapshot`
/// - `remote_manager_bridge_inbound_message`
/// - `remote_manager_bridge_outbound_message`
///
/// `execution_event`, `remote_manager_bridge_inbound_message`, and
/// `remote_manager_bridge_outbound_message` export variant-oriented schemas via
/// `oneOf`; the other top-level members export object schemas.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SchemaBundle {
    pub execution_event: Value,
    pub planner_context_packet: Value,
    pub session_compaction: Value,
    pub session_snapshot: Value,
    pub tool_call: Value,
    pub tool_result: Value,
    pub remote_control_request_envelope: Value,
    pub remote_control_response_envelope: Value,
    pub remote_control_cancel_envelope: Value,
    pub remote_control_request_record: Value,
    pub remote_control_session_snapshot: Value,
    pub remote_manager_bridge_inbound_message: Value,
    pub remote_manager_bridge_outbound_message: Value,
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
        session_compaction: serde_json::to_value(schema_for!(SessionCompaction)).expect("schema"),
        session_snapshot: serde_json::to_value(schema_for!(SessionSnapshot)).expect("schema"),
        tool_call: serde_json::to_value(schema_for!(ToolCall)).expect("schema"),
        tool_result: serde_json::to_value(schema_for!(ToolResult)).expect("schema"),
        remote_control_request_envelope: serde_json::to_value(schema_for!(
            RemoteControlRequestEnvelope
        ))
        .expect("schema"),
        remote_control_response_envelope: serde_json::to_value(schema_for!(
            RemoteControlResponseEnvelope
        ))
        .expect("schema"),
        remote_control_cancel_envelope: serde_json::to_value(schema_for!(
            RemoteControlCancelEnvelope
        ))
        .expect("schema"),
        remote_control_request_record: serde_json::to_value(schema_for!(
            RemoteControlRequestRecord
        ))
        .expect("schema"),
        remote_control_session_snapshot: serde_json::to_value(schema_for!(
            RemoteControlSessionSnapshot
        ))
        .expect("schema"),
        remote_manager_bridge_inbound_message: serde_json::to_value(schema_for!(
            RemoteManagerBridgeInboundMessage
        ))
        .expect("schema"),
        remote_manager_bridge_outbound_message: serde_json::to_value(schema_for!(
            RemoteManagerBridgeOutboundMessage
        ))
        .expect("schema"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract_entry(key: &str) -> SchemaBundleContractEntry {
        SCHEMA_BUNDLE_CONTRACT
            .iter()
            .copied()
            .find(|entry| entry.key_str() == key)
            .expect("schema bundle contract entry")
    }

    fn sorted_contract_keys() -> Vec<&'static str> {
        let mut keys = SCHEMA_BUNDLE_CONTRACT
            .iter()
            .map(|entry| entry.key_str())
            .collect::<Vec<_>>();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn schema_bundle_lookup_helpers_follow_top_level_contract() {
        let bundle = export_schema_bundle();
        let planner_context = contract_entry("planner_context_packet");
        let execution_event = contract_entry("execution_event");

        assert!(planner_context.variant_schema_variants(&bundle).is_none());
        assert!(execution_event.object_schema_type(&bundle).is_none());
        assert_eq!(
            SCHEMA_BUNDLE_CONTRACT
                .iter()
                .copied()
                .find(|entry| entry.key_str() == "missing_schema"),
            None
        );
    }

    #[test]
    fn schema_bundle_exposes_expected_top_level_schema_shapes() {
        let bundle = export_schema_bundle();
        for entry in SCHEMA_BUNDLE_CONTRACT {
            if entry.is_variant() {
                let _ = entry
                    .schema(&bundle)
                    .as_object()
                    .expect("schema bundle entry should serialize as object");
                assert!(
                    entry.variant_schema_variants(&bundle).is_some(),
                    "expected oneOf schema shape for {}",
                    entry.key_str()
                );
            } else {
                assert_eq!(
                    entry.object_schema_type(&bundle),
                    Some("object"),
                    "expected object schema type for {}",
                    entry.key_str()
                );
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

        assert_eq!(keys, sorted_contract_keys());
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

        assert_eq!(keys, sorted_contract_keys());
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

        assert_eq!(values, sorted_contract_keys());
    }

    #[test]
    fn schema_bundle_contract_preserves_existing_order_and_appends_bridge_messages_at_tail() {
        assert_eq!(
            SCHEMA_BUNDLE_CONTRACT
                .iter()
                .map(|entry| entry.key_str())
                .collect::<Vec<_>>(),
            vec![
                "execution_event",
                "planner_context_packet",
                "session_compaction",
                "session_snapshot",
                "tool_call",
                "tool_result",
                "remote_control_request_envelope",
                "remote_control_response_envelope",
                "remote_control_cancel_envelope",
                "remote_control_request_record",
                "remote_control_session_snapshot",
                "remote_manager_bridge_inbound_message",
                "remote_manager_bridge_outbound_message",
            ]
        );
    }

    #[test]
    fn planner_context_packet_schema_exposes_resume_and_budget_fields() {
        let bundle = export_schema_bundle();
        let planner_context = contract_entry("planner_context_packet");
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
        let session_compaction = contract_entry("session_compaction");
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
        let session_snapshot = contract_entry("session_snapshot");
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
        let tool_call = contract_entry("tool_call");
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
        let tool_result = contract_entry("tool_result");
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
        let tool_result = contract_entry("tool_result");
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
        let tool_result = contract_entry("tool_result");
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
        let execution_event = contract_entry("execution_event");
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

    #[test]
    fn remote_control_request_envelope_schema_exposes_target_and_payload_fields() {
        let bundle = export_schema_bundle();
        let request_envelope = contract_entry("remote_control_request_envelope");
        let properties = request_envelope
            .object_schema_properties(&bundle)
            .expect("remote control request envelope schema properties");

        for key in [
            "request_id",
            "session_id",
            "actor_role",
            "kind",
            "target",
            "payload",
        ] {
            assert!(
                properties.contains_key(key),
                "missing remote control request envelope schema key: {key}"
            );
        }
    }

    #[test]
    fn remote_control_request_record_schema_exposes_lifecycle_fields() {
        let bundle = export_schema_bundle();
        let request_record = contract_entry("remote_control_request_record");
        let properties = request_record
            .object_schema_properties(&bundle)
            .expect("remote control request record schema properties");

        for key in [
            "request_id",
            "session_id",
            "state",
            "boundary",
            "control_request",
            "resolution_summary",
            "attach_payload",
            "cancelled_by",
            "cancel_reason",
        ] {
            assert!(
                properties.contains_key(key),
                "missing remote control request record schema key: {key}"
            );
        }
    }

    #[test]
    fn remote_control_session_snapshot_schema_exposes_manager_view_fields() {
        let bundle = export_schema_bundle();
        let session_snapshot = contract_entry("remote_control_session_snapshot");
        let properties = session_snapshot
            .object_schema_properties(&bundle)
            .expect("remote control session snapshot schema properties");

        for key in ["session_id", "boundary", "control_request", "requests"] {
            assert!(
                properties.contains_key(key),
                "missing remote control session snapshot schema key: {key}"
            );
        }
    }

    #[test]
    fn remote_manager_bridge_message_schemas_export_variant_contracts() {
        let bundle = export_schema_bundle();
        let inbound = contract_entry("remote_manager_bridge_inbound_message");
        let outbound = contract_entry("remote_manager_bridge_outbound_message");

        for (entry, variant_name) in [
            (inbound, "Open"),
            (inbound, "Request"),
            (inbound, "Cancel"),
            (outbound, "Opened"),
            (outbound, "RequestResult"),
            (outbound, "CancelResult"),
        ] {
            assert!(
                entry.variant_schema_variants(&bundle).is_some(),
                "expected variant schema for {}",
                entry.key_str()
            );
            assert!(
                entry
                    .variant_schema_variants(&bundle)
                    .expect("variant schema")
                    .iter()
                    .any(|variant| {
                        variant
                            .get("properties")
                            .and_then(serde_json::Value::as_object)
                            .is_some_and(|properties| properties.contains_key(variant_name))
                    }),
                "missing {variant_name} variant in {} schema",
                entry.key_str()
            );
        }
    }
}
