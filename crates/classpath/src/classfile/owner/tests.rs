use super::Walk;
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use serde::Deserialize;
use std::{env, fs::File, io::Read, path::PathBuf};
use zip::ZipArchive;

#[derive(Deserialize)]
struct Observations {
    requests: Vec<(String, Query)>,
    offsets: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Query {
    symbol_fqn: String,
}

fn expected(rows: &str) -> Result<Vec<String>> {
    let mut visits = Vec::new();
    let mut total = None;
    for line in rows.lines() {
        let mut fields = line.split('\t');
        match fields.next() {
            Some("visit") => {
                let n = fields.next().context("Missing ordinal")?.parse::<usize>()?;
                ensure!(n == visits.len() + 1, "Missing or repeated visit {n}");
                let ty = fields.next().context("Missing PSI type")?;
                let (ty, _) = ty.split_once('@').context("Missing PSI identity")?;
                let ty = ty
                    .strip_prefix("com.intellij.psi.impl.compiled.Cls")
                    .context("Expected compiled PSI")?;
                visits.push(ty.replace("Impl", ""));
            }
            Some("scan") => {
                ensure!(total.is_none(), "Multiple scans for one owner");
                total = Some(fields.nth(1).context("Missing total")?.parse::<usize>()?);
            }
            _ => {}
        }
    }
    ensure!(
        !visits.is_empty() && total == Some(visits.len()),
        "Incomplete scan"
    );
    Ok(visits)
}

/// Full preorder from live.py --owners. No IDE or SDK files in the repository.
#[test]
#[ignore = "requires JDK 8 and the RIVO_TEST_OWNER_TRACE observation directory"]
fn compiled_children_in_visit_order() -> Result<()> {
    let dir = PathBuf::from(
        env::var_os("RIVO_TEST_OWNER_TRACE").context("Missing observation directory")?,
    );
    let report: Observations = serde_json::from_reader(File::open(dir.join("idea.json"))?)?;
    let events = std::fs::read_to_string(dir.join("events.tsv"))?;
    ensure!(
        !report.requests.is_empty() && report.offsets.len() == report.requests.len() + 1,
        "Incomplete requests"
    );
    let home = rivo_toolchain::jdk::java_home().context("Set JAVA_HOME to the observed JDK")?;
    let mut rt = ZipArchive::new(File::open(home.join("jre/lib/rt.jar"))?)?;
    let mut differences = Vec::new();
    let mut total = 0;
    for ((_, query), span) in report.requests.iter().zip(report.offsets.windows(2)) {
        let class = query
            .symbol_fqn
            .split('(')
            .next()
            .and_then(|s| s.rsplit_once('.'))
            .context("Expected a qualified member")?
            .0
            .replace('.', "/");
        let types = expected(
            events
                .get(span[0]..span[1])
                .context("Invalid observation offsets")?,
        )
        .with_context(|| class.clone())?;
        let walk = Walk::read(&class, &Budget::seconds(15), |name| {
            let mut file = rt.by_name(&format!("{name}.class"))?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        })?
        .context("Missing root class")?;
        let actual = walk.visits.trace;
        total += types.len();
        if actual != types {
            let first = types
                .iter()
                .zip(&actual)
                .take_while(|(a, b)| a == b)
                .count();
            differences.push(format!(
                "{class} IDEA {} Rivo {}, first {} {:?} {:?}",
                types.len(),
                actual.len(),
                first + 1,
                types.get(first),
                actual.get(first)
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    println!("{} scans, {total} visits", report.requests.len());
    Ok(())
}

/// JVM constant-pool sharing can make a small class refer to the same long
/// descriptor in many different declarations. Limit the expanded view too.
#[test]
fn shared_descriptors_obey_the_owner_budget() -> Result<()> {
    fn declarations(n: u16) -> Vec<u8> {
        fn utf8(out: &mut Vec<u8>, name: &str) {
            out.push(1);
            out.extend((name.len() as u16).to_be_bytes());
            out.extend(name.as_bytes());
        }
        let mut data = b"\xca\xfe\xba\xbe\0\0\0\x34".to_vec();
        data.extend((6 + n).to_be_bytes());
        utf8(&mut data, "Root");
        data.extend([7, 0, 1]);
        utf8(&mut data, "java/lang/Object");
        data.extend([7, 0, 3]);
        utf8(&mut data, &format!("()L{};", "T".repeat(60_000)));
        for index in 0..n {
            utf8(&mut data, &format!("get{index}"));
        }
        // public abstract class, no interfaces or fields
        data.extend([4, 33, 0, 2, 0, 4, 0, 0, 0, 0]);
        data.extend(n.to_be_bytes());
        for index in 0..n {
            data.extend([4, 1]);
            data.extend((6 + index).to_be_bytes());
            data.extend([0, 5, 0, 0]);
        }
        data.extend([0, 0]);
        data
    }
    let scan = |n| Walk::read("Root", &Budget::seconds(5), |_| Ok(Some(declarations(n))));
    let small = scan(3)?.context("Missing root")?;
    assert_eq!(small.classes[0].methods.len(), 3);
    assert!(scan(256).is_err_and(|e| e.to_string().contains("declaration budget")));
    Ok(())
}
