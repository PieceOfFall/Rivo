use super::Statements;

pub(super) const SQL:Statements=Statements{
    schemas:"SELECT CAST(NULL AS VARCHAR2(1)),username FROM all_users ORDER BY username",
    objects:"SELECT object_name, CASE object_type WHEN 'FUNCTION' THEN 'routine'
                WHEN 'PROCEDURE' THEN 'routine' ELSE LOWER(REPLACE(object_type,' ','-')) END, object_type
             FROM all_objects WHERE owner=SYS_CONTEXT('USERENV','CURRENT_SCHEMA')
             AND object_type IN ('TABLE','VIEW','MATERIALIZED VIEW','INDEX','SEQUENCE','FUNCTION','PROCEDURE','PACKAGE','TRIGGER')",
    columns:"SELECT table_name,column_name,data_type,DECODE(nullable,'Y','YES','NO'),
                CASE WHEN default_length IS NOT NULL THEN '(defined)' END,
                CASE WHEN identity_column='YES' OR virtual_column='YES' THEN 'YES' ELSE 'NO' END
             FROM all_tab_cols WHERE owner=SYS_CONTEXT('USERENV','CURRENT_SCHEMA')
             AND hidden_column='NO' ORDER BY table_name,column_id",
    constraints:"SELECT c.table_name, c.constraint_name || ' ' ||
                DECODE(c.constraint_type,'P','PRIMARY KEY','R','FOREIGN KEY','U','UNIQUE','C','CHECK',c.constraint_type)
                || ' (' || LISTAGG(k.column_name,',') WITHIN GROUP (ORDER BY k.position) || ')'
             FROM all_constraints c JOIN all_cons_columns k ON c.owner=k.owner AND c.constraint_name=k.constraint_name
             WHERE c.owner=SYS_CONTEXT('USERENV','CURRENT_SCHEMA')
             GROUP BY c.table_name,c.constraint_name,c.constraint_type",
    indexes:"SELECT table_name, index_name || ' (' || LISTAGG(column_name,',') WITHIN GROUP (ORDER BY column_position) || ')'
             FROM all_ind_columns WHERE index_owner=SYS_CONTEXT('USERENV','CURRENT_SCHEMA')
             GROUP BY table_name,index_name",
};
