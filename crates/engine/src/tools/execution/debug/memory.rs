use super::{Invocation, Registry, scoped};
use crate::schema::{boolean, int, string, strings};
use anyhow::Result;
use rivo_debug::{Inspect, MemoryQuery};
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(
        scoped(
            "jvm_debug_memory_class_snapshot",
            "Save a heap baseline or compare instance counts against an earlier snapshot.",
        )
        .opt(
            "baselineId",
            string(),
            "An earlier snapshot in this session.",
        )
        .opt(
            "gcBefore",
            boolean(),
            "Release sampled handles and request collection before counting.",
        )
        .opt("gcCycles", int(), "Collection cycles from 1 to 10.")
        .opt("limit", int(), "Maximum classes, up to 500.")
        .opt(
            "minDelta",
            int(),
            "Minimum positive instance count increase.",
        )
        .opt(
            "includePackagePrefixes",
            strings(),
            "Only include class names starting with these prefixes.",
        ),
        inspect,
    );
    registry.asynchronous(
        scoped(
            "jvm_debug_memory_get_instances",
            "Sample instances and get field definitions for a type returned by a snapshot.",
        )
        .req("typeHandle", string(), "Previously issued type handle.")
        .opt("limit", int(), "Number of records, up to 50."),
        inspect,
    );
    let text = json!({"type":["string","null"]});
    let reads = json!({"type":"array","items":{"type":"object","properties":{"handle":text,"fieldPath":text,"label":text,"typeHandle":text},"required":[]}});
    registry.asynchronous(
        scoped(
            "jvm_debug_memory_read_fields",
            "Read static or instance fields directly. Each read has a separate value or error.",
        )
        .req("reads", reads, "Field paths with an object or type handle.")
        .opt(
            "groupBy",
            strings(),
            "Group handles by the values of selected fields.",
        ),
        inspect,
    );
    registry.asynchronous(
        scoped(
            "jvm_debug_memory_closest_gc_roots",
            "Use the JDWP agent to trace bounded JVM referrers to verified static fields and stack roots. The IDEA wire label is memory_agent.",
        )
        .req(
            "objectHandles",
            strings(),
            "Handles from recent memory samples.",
        ),
        inspect,
    );
}

async fn inspect(i: Invocation) -> Result<Value> {
    let s = i.workspace.debugger.session(i.args["sessionId"].as_str())?;
    let request = match i.name {
        "jvm_debug_memory_class_snapshot" => MemoryQuery::Snapshot(serde_json::from_value(i.args)?),
        "jvm_debug_memory_get_instances" => MemoryQuery::Instances {
            ty: crate::string(&i.args, "typeHandle")?.into(),
            limit: crate::number(&i.args, "limit", 5)?.try_into()?,
        },
        "jvm_debug_memory_read_fields" => MemoryQuery::Fields {
            reads: serde_json::from_value(i.args["reads"].clone())?,
            groups: if i.args["groupBy"].is_null() {
                Vec::new()
            } else {
                serde_json::from_value(i.args["groupBy"].clone())?
            },
        },
        "jvm_debug_memory_closest_gc_roots" => {
            MemoryQuery::Roots(serde_json::from_value(i.args["objectHandles"].clone())?)
        }
        _ => unreachable!(),
    };
    let mut result = s.inspect(Inspect::Memory(request), &i.budget).await?;
    // The strict protocol defines a single backend tag for the memory agent.
    // Rivo obtains the live graph from the JDK's built-in JDWP agent.
    if !i.enhanced && i.name == "jvm_debug_memory_closest_gc_roots" {
        result["backend"] = "memory_agent".into();
    }
    Ok(result)
}
