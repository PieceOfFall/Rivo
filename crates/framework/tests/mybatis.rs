use anyhow::Result;
use rivo_core::Budget;
use rivo_framework::mybatis::{BindingKind, Mapper};

#[test]
fn statements_and_links_have_unambiguous_utf8_source_ranges() -> Result<()> {
    let xml = r#"<?xml version="1.0"?>
<!DOCTYPE mapper PUBLIC "-//mybatis.org//DTD Mapper 3.0//EN" "https://mybatis.org/dtd/mybatis-3-mapper.dtd">
<mapper namespace='app.UserMapper'>
  <!-- 中文 <select id="find"/> -->
  <sql id="cols">id,name</sql>
  <resultMap id="row" type="app.User">
    <association property="address" select="find"/>
  </resultMap>
  <select parameterType="long" id = "find" resultMap="row">
     SELECT <include refid="cols"/> FROM users WHERE id = #{id}
  </select>
  <select id="owner" resultType="app.Owner"><![CDATA[select 'find' from t]]></select>
</mapper>"#;
    let budget = Budget::seconds(3);
    let m = Mapper::parse(xml, &budget)?.unwrap();
    assert_eq!(m.namespace.text, "app.UserMapper");
    assert_eq!(&xml[m.namespace.range.clone()], "app.UserMapper");
    let links = m.method_links("app.UserMapper", "find").collect::<Vec<_>>();
    assert_eq!(links.len(), 2);
    for l in &links {
        assert_eq!(&xml[l.value.range.clone()], "find");
    }
    assert_eq!(links[0].kind, BindingKind::NestedSelect);
    assert_eq!(links[1].kind, BindingKind::Statement);
    assert_eq!(m.method_links("other.UserMapper", "find").count(), 0);
    assert_eq!(m.statements.len(), 2);
    let sql = m.statement_sql("find", xml)?.unwrap();
    assert!(sql.contains("SELECT id,name FROM users"), "{sql}");
    assert!(sql.contains("#{id}"));
    assert!(
        m.statement_sql("owner", xml)?
            .unwrap()
            .contains("select 'find'")
    );
    Ok(())
}

#[test]
fn mapper_rejects_invalid_xml_and_cycles_and_skips_other_documents() -> Result<()> {
    let b = Budget::seconds(3);
    assert!(Mapper::parse("<project/>", &b)?.is_none());
    assert!(Mapper::parse("<mapper namespace='a'><select id='b'></mapper>", &b).is_err());
    let raw = "<mapper namespace='a'><sql id='q'><include refid='q'/></sql><select id='b'><include refid='q'/></select></mapper>";
    let mapper = Mapper::parse(raw, &b)?.unwrap();
    assert!(mapper.statement_sql("b", raw).is_err());
    Ok(())
}
