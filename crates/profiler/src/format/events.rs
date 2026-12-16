use super::{
    pool::Pool,
    reader::Reader,
    row::{Decoder, Row},
};
use crate::report::{Allocation, Monitor, Report, Sample};
use anyhow::{Context, Result, ensure};

fn nanos(ticks: u64, hz: u64) -> Result<u64> {
    (u128::from(ticks) * 1_000_000_000 / u128::from(hz))
        .try_into()
        .context("JFR duration overflow")
}

pub(super) fn read(
    data: &[u8],
    hz: u64,
    pool: &Pool,
    report: &mut Report<'_>,
    decoder: &mut Decoder<'_>,
) -> Result<()> {
    let mut input = Reader::new(data);
    let mut row = Row::default();
    let mut count = 0;
    while input.remaining() != 0 {
        if count % 4096 == 0 {
            decoder.budget.check()?;
        }
        let (id, mut record) = input.record()?;
        count += 1;
        if id < 2 {
            continue;
        }
        let ty = decoder.layout.get(id)?;
        let name = ty.name.as_str();
        if !matches!(
            name,
            "jdk.ExecutionSample"
                | "jdk.NativeMethodSample"
                | "jdk.CPULoad"
                | "jdk.ObjectAllocationInNewTLAB"
                | "jdk.ObjectAllocationOutsideTLAB"
                | "jdk.ObjectAllocationSample"
                | "jdk.GarbageCollection"
                | "jdk.JavaMonitorEnter"
                | "jdk.JavaMonitorWait"
                | "jdk.ThreadPark"
        ) {
            continue;
        }
        decoder.decode(&mut record, ty, &mut row)?;
        ensure!(
            record.remaining() == 0,
            "Unexpected layout of a JFR profiling event"
        );
        let value = |key| row.number(ty, key);
        let float = |key| -> Result<f64> {
            let f = f32::from_bits(value(key)? as u32);
            ensure!(f.is_finite(), "Invalid JFR load measurement");
            Ok(f.into())
        };
        let sample = match name {
            "jdk.ExecutionSample" | "jdk.NativeMethodSample" => Sample::Cpu {
                native: name == "jdk.NativeMethodSample",
            },
            "jdk.CPULoad" => {
                report.load(
                    float("jvmUser")?,
                    float("jvmSystem")?,
                    float("machineTotal")?,
                );
                continue;
            }
            "jdk.GarbageCollection" => {
                report.collection(
                    nanos(value("duration")?, hz)?,
                    nanos(value("sumOfPauses")?, hz)?,
                    nanos(value("longestPause")?, hz)?,
                )?;
                continue;
            }
            "jdk.JavaMonitorEnter" | "jdk.JavaMonitorWait" | "jdk.ThreadPark" => {
                let action = match name {
                    "jdk.JavaMonitorEnter" => Monitor::Enter,
                    "jdk.JavaMonitorWait" => Monitor::Wait,
                    _ => Monitor::Park,
                };
                Sample::Monitor(action, nanos(value("duration")?, hz)?)
            }
            _ => {
                let allocation = match name {
                    "jdk.ObjectAllocationSample" => Allocation::Weighted(value("weight")?),
                    "jdk.ObjectAllocationInNewTLAB" => Allocation::Refill {
                        tlab: value("tlabSize")?,
                        object: value("allocationSize")?,
                    },
                    _ => Allocation::Outside(value("allocationSize")?),
                };
                Sample::Allocation(value("objectClass")?, allocation)
            }
        };
        let stack = pool.frames(value("stackTrace")?);
        report.observe(
            sample,
            stack,
            |id| pool.method(id),
            |id| pool.class_name(id),
        )?;
    }
    Ok(())
}
