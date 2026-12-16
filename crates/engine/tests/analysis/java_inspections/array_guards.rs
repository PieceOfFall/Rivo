//! Array null guards are scoped to the same receiver and stable subscript.
use super::parameter_flow::inspect_for_array;
use anyhow::{Result, ensure};

async fn check(body: &str, fragment: &str) -> Result<()> {
    let rows = inspect_for_array(body).await?;
    let expected = if fragment.is_empty() {
        rows.is_empty()
    } else {
        rows.iter().any(|m| m.contains(fragment))
    };
    ensure!(expected, "{body}: {rows:?}");
    Ok(())
}

#[tokio::test]
async fn array_checks_remember_the_same_index_across_guards_and_aliases() -> Result<()> {
    for body in [
        "if(a[i]==null)return 0;return a[i].length();",
        "String[] b=a; if(a[i]!=null)return b[i].length();return 0;",
        "return a[0]!=null ? a[0].length() : 0;",
        "if(a[i]!=null && !a[i].isEmpty())return 1;return 0;",
        "if(a[i]==null || a[i].isEmpty())return 0;return 1;",
        "int n=0; for(int k=0;k<a.length;k++){ if(a[k]!=null)n+=a[k].length(); } return n;",
        "StringBuilder b=new StringBuilder(); if(a[i]==null)return 0; b.append(\"type\").append(a[i].getClass().getName()); return b.length();",
        "if(a[i]==null)a[i]=\"ok\"; return a[i].length();",
    ] {
        check(body, "").await?;
    }
    check(
        "if(a[i]==null)return a[i].length();return 0;",
        "will produce",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn changing_receiver_index_or_contents_invalidates_only_justified_facts() -> Result<()> {
    for body in [
        "if(a[i]==null)return 0;i++;return a[i].length();",
        "if(a[i++]==null)return 0;return a[i].length();",
        "if(a[i]==null)return 0;return a[j].length();",
        "if(a[0]==null)return 0;return a[1].length();",
        "if(a[i]==null)return 0;java.util.Arrays.fill(a,null);return a[i].length();",
        "String[] b=a; if(b[0]==null)return 0;a[j]=null;return b[0].length();",
        "if(a[i]==null)return 0;a[j]=null;return a[i].length();",
        "if(a[i]==null)return 0;a=other;return a[i].length();",
        "if(a[i]==null && j>0)return 0;return a[i].length();",
        "if(j>0)a[i]=\"ok\";return a[i].length();",
    ] {
        check(body, "may produce").await?;
    }
    check(
        "if(a[i]==null)return 0;a[i]=null;return a[i].length();",
        "will produce",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn deferred_and_loop_reads_may_observe_mutated_array_elements() -> Result<()> {
    for body in [
        "if(a[i]==null)return 0; java.util.function.IntSupplier f=()->a[i].length(); a[i]=null; return f.getAsInt();",
        "if(a[i]==null)return 0; int x=0; while(j-->0){ x+=a[i].length(); a[i]=null; } return x;",
        "if(a[i]==null)return 0; other[i]=null; return a[i].length();",
        "if(a[0]==null)return 0; String[] b=other; if(i>0)b=a; b[0]=null; return a[0].length();",
    ] {
        check(body, "may produce").await?;
    }
    Ok(())
}

#[tokio::test]
async fn index_checks_respect_parentheses_alias_rebinding_and_literal_values() -> Result<()> {
    for body in [
        "if(null==a[(i)])return 0;return a[i].length();",
        "if(a[i]==null)return 0;String[] copy=a; a=other;return copy[i].length();",
        "a[40]=\"a=b\"; a[50]=null;return a[40].length();",
        "a[i]=\"+-\";return a[i].length();",
        "assert a[i]!=null;return a[i].length();",
    ] {
        check(body, "").await?;
    }
    check("a[i]=(a=other)[j];return a[i].length();", "may produce").await?;
    Ok(())
}
