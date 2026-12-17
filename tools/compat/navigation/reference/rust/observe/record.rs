use super::{emit, read::Stop};
use anyhow::{Result, bail};

const COMPARATOR: &str = "com.intellij.psi.util.proximity.PsiProximityComparator";

pub(super) fn record(
    data: &mut Stop,
    method: &str,
    offset: u64,
    printed_weighers: &mut bool,
) -> Result<()> {
    match method {
        "lambda$processContributorNames$0" => emit("accepted", &[data.text("s")?]),
        "processByNames" => emit(
            "plan",
            &[
                data.text("model")?,
                data.text("parameters.myCompletePattern")?,
                data.text("parameters.myLocalPatternName")?,
                data.text("parameters.myLimit")?,
                data.text("base.maximumListSizeLimit")?,
                data.text("context")?,
                data.size("namesList")?,
            ],
        ),
        "processContributorNames" => emit(
            "contributor",
            &[
                data.text("this")?,
                data.text("parameters.myCompletePattern")?,
                data.text("contributor")?,
                data.size("filter")?,
            ],
        ),
        "invokeSuspend$lambda$2$0$0" => emit(
            "map",
            &[
                data.text("navigationItem")?,
                data.text("searchItem.filePath")?,
                data.size("$items")?,
                data.text("$effectiveLimit")?,
                (offset == 81).to_string(),
                data.text("searchItem.startLine.value")?,
            ],
        ),
        "invokeSuspend$lambda$0" => emit(
            "window",
            &[
                data.text("$viewModel.model")?,
                data.size("elements")?,
                data.text("$remaining")?,
                data.text("completed")?,
            ],
        ),
        "namedDescendants" if offset == 59 => {
            emit("visit", &[data.text("visited")?, data.text("element")?])
        }
        "namedDescendants" if offset == 93 => emit(
            "descendant",
            &[
                data.text("name")?,
                data.text("visited")?,
                data.text("element")?,
            ],
        ),
        "namedDescendants" => emit(
            "scan",
            &[
                data.text("name")?,
                data.text("visited")?,
                data.size("result")?,
            ],
        ),
        "resolveTargetPsiElements$addCandidates" => emit(
            "source",
            &[
                data.caller()?.location.offset.to_string(),
                data.text("matchedInputPattern")?,
                data.size("elements")?,
                data.size("candidates")?,
            ],
        ),
        "resolveTargetSymbol" if offset == 625 => emit(
            "selection",
            &[
                data.text("symbolFqn")?,
                data.size("matchingCandidates")?,
                data.size("exactCandidates")?,
                data.size("resolvedCandidates")?,
            ],
        ),
        "resolveTargetSymbol" => emit(
            if offset == 366 { "plain" } else { "fallback" },
            &[
                data.text("targetElement.element")?,
                data.text("targetElement.matchedInputPattern")?,
                data.text("candidate.identityKey")?,
                data.text("candidate.signature")?,
            ],
        ),
        "addUsage" => emit(
            "usage",
            &[
                data.text("node.symbol.identityKey")?,
                data.text("node.usageCount")?,
                data.text("mutableNode.usageCount")?,
                data.text("mutableNode.node.symbol.identityKey")?,
            ],
        ),
        "process" => emit(
            "reference",
            &[
                data.text("method")?,
                data.text("methodToFind")?,
                data.text("key")?,
                data.text("reference")?,
                data.text("d.myUsageCount")?,
                data.size("d.myReferences")?,
            ],
        ),
        "areClassesRelated" => emit(
            "related",
            &[
                offset.to_string(),
                data.text("expectedQualifierClass")?,
                data.text("receiverClass")?,
                if offset == 73 {
                    data.text("receiverExtends")?
                } else {
                    "-".into()
                },
            ],
        ),
        "processImplicitConstructorCall" => emit(
            "implicit",
            &[
                data.text("usage")?,
                data.text("constructor")?,
                data.text("resolved")?,
                data.text("resolvesToThisConstructor")?,
            ],
        ),
        "compareTo" => {
            let caller = data.caller()?;
            if data.type_name(caller.location.class)? != COMPARATOR {
                return Ok(());
            }
            if !*printed_weighers {
                emit("weighers", &[data.weights("this.myWeighers")?])?;
                *printed_weighers = true;
            }
            let first = data.local_at(caller, "element1")?;
            let second = data.local_at(caller, "element2")?;
            emit(
                "compare",
                &[
                    offset.to_string(),
                    data.display(first)?,
                    data.display(second)?,
                    if offset == 106 {
                        "-".into()
                    } else {
                        data.text("i")?
                    },
                    data.weights("this.myComputedWeighs")?,
                    data.weights("comparable.myComputedWeighs")?,
                ],
            )
        }
        _ => bail!("Unexpected method {method}"),
    }
}
