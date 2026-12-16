use super::Statements;

pub(super) const SQL:Statements=Statements{
    schemas:"SELECT '',schema_name FROM information_schema.schemata ORDER BY schema_name",
    objects:"SELECT table_name, IF(table_type='VIEW','view','table'),table_comment
             FROM information_schema.tables WHERE table_schema=DATABASE()
             UNION ALL SELECT routine_name, 'routine', routine_type
             FROM information_schema.routines WHERE routine_schema=DATABASE()
             UNION ALL SELECT trigger_name, 'trigger', event_object_table
             FROM information_schema.triggers WHERE trigger_schema=DATABASE()
             UNION ALL SELECT DISTINCT index_name, 'index', table_name
             FROM information_schema.statistics WHERE table_schema=DATABASE()",
    columns:"SELECT table_name,column_name,column_type,is_nullable,column_default,
             IF(extra LIKE '%auto_increment%' OR generation_expression<>'','YES','NO')
             FROM information_schema.columns WHERE table_schema=DATABASE() ORDER BY table_name,ordinal_position",
    constraints:"SELECT t.table_name,CONCAT(t.constraint_name,' ',t.constraint_type,' (',
              COALESCE(GROUP_CONCAT(k.column_name ORDER BY k.ordinal_position),''),')',
              COALESCE(CONCAT(' REFERENCES ',MAX(k.referenced_table_name),' (',GROUP_CONCAT(k.referenced_column_name ORDER BY k.ordinal_position),')'),''))
             FROM information_schema.table_constraints t LEFT JOIN information_schema.key_column_usage k
             USING (table_schema,table_name,constraint_name)
             WHERE t.table_schema=DATABASE() GROUP BY t.table_name,t.constraint_name,t.constraint_type",
    indexes:"SELECT table_name,CONCAT(IF(MIN(non_unique)=0,'UNIQUE ',''),index_name,' (',
             GROUP_CONCAT(COALESCE(column_name,'expression') ORDER BY seq_in_index),')')
             FROM information_schema.statistics WHERE table_schema=DATABASE() GROUP BY table_name,index_name",
};
