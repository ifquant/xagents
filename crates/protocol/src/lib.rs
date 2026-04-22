use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use xagents_core::{
    ExecutionEvent, PlannerContextPacket, SessionCompaction, SessionSnapshot, ToolCall, ToolResult,
};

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
        assert!(bundle.execution_event.is_object());
        assert!(bundle.planner_context_packet.is_object());
        assert!(bundle.tool_call.is_object());
        assert!(bundle.tool_result.is_object());
        assert!(bundle.session_snapshot.is_object());
        assert!(bundle.session_compaction.is_object());
    }

    #[test]
    fn schema_bundle_exposes_expected_top_level_schema_shapes() {
        let bundle = export_schema_bundle();
        assert!(
            bundle
                .execution_event
                .get("oneOf")
                .and_then(serde_json::Value::as_array)
                .is_some()
        );

        for (name, schema) in [
            ("planner_context_packet", &bundle.planner_context_packet),
            ("tool_call", &bundle.tool_call),
            ("tool_result", &bundle.tool_result),
            ("session_snapshot", &bundle.session_snapshot),
            ("session_compaction", &bundle.session_compaction),
        ] {
            assert_eq!(
                schema.get("type").and_then(serde_json::Value::as_str),
                Some("object"),
                "expected object schema type for {name}"
            );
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
            vec![
                "execution_event",
                "planner_context_packet",
                "session_compaction",
                "session_snapshot",
                "tool_call",
                "tool_result"
            ]
        );
    }

    #[test]
    fn schema_bundle_schema_exposes_all_exported_schema_properties() {
        let schema = serde_json::to_value(schema_for!(SchemaBundle)).expect("schema bundle schema");
        let properties = schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .expect("schema bundle schema properties");

        for key in [
            "execution_event",
            "planner_context_packet",
            "session_compaction",
            "session_snapshot",
            "tool_call",
            "tool_result",
        ] {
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
            vec![
                "execution_event",
                "planner_context_packet",
                "session_compaction",
                "session_snapshot",
                "tool_call",
                "tool_result",
            ]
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
            vec![
                "execution_event",
                "planner_context_packet",
                "session_compaction",
                "session_snapshot",
                "tool_call",
                "tool_result",
            ]
        );
    }

    #[test]
    fn planner_context_packet_schema_exposes_resume_and_budget_fields() {
        let bundle = export_schema_bundle();
        let properties = bundle
            .planner_context_packet
            .get("properties")
            .and_then(serde_json::Value::as_object)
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
        let properties = bundle
            .session_compaction
            .get("properties")
            .and_then(serde_json::Value::as_object)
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
        let properties = bundle
            .session_snapshot
            .get("properties")
            .and_then(serde_json::Value::as_object)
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
        let properties = bundle
            .tool_call
            .get("properties")
            .and_then(serde_json::Value::as_object)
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
        let properties = bundle
            .tool_result
            .get("properties")
            .and_then(serde_json::Value::as_object)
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
        let definitions = bundle
            .tool_result
            .get("definitions")
            .and_then(serde_json::Value::as_object)
            .expect("tool result schema definitions");
        let error_schema = definitions
            .get("ToolError")
            .and_then(|schema| schema.get("properties"))
            .and_then(serde_json::Value::as_object)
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
        let definitions = bundle
            .tool_result
            .get("definitions")
            .and_then(serde_json::Value::as_object)
            .expect("tool result schema definitions");
        let error_kind_enum = definitions
            .get("ToolErrorKind")
            .and_then(|schema| schema.get("enum"))
            .and_then(serde_json::Value::as_array)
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
        let variants = bundle
            .execution_event
            .get("oneOf")
            .and_then(serde_json::Value::as_array)
            .expect("execution event schema variants");

        let variant_properties = |variant_name: &str| {
            variants
                .iter()
                .find_map(|variant| {
                    variant
                        .get("properties")
                        .and_then(serde_json::Value::as_object)
                        .and_then(|properties| properties.get(variant_name))
                        .and_then(|inner| inner.get("properties"))
                        .and_then(serde_json::Value::as_object)
                })
                .unwrap_or_else(|| panic!("missing execution event variant schema: {variant_name}"))
        };

        for key in [
            "observation",
            "control_plane_budget",
            "non_consuming_resumed",
        ] {
            assert!(
                variant_properties("CoordinatorObservationRecorded").contains_key(key),
                "missing CoordinatorObservationRecorded schema key: {key}"
            );
        }

        for key in [
            "queue_update_action",
            "resume_confirmation_source",
            "resume_stop_reason",
        ] {
            assert!(
                variant_properties("TaskQueueRecorded").contains_key(key),
                "missing TaskQueueRecorded schema key: {key}"
            );
        }

        for key in ["call_id", "result"] {
            assert!(
                variant_properties("ToolCallCompleted").contains_key(key),
                "missing ToolCallCompleted schema key: {key}"
            );
        }
    }
}
