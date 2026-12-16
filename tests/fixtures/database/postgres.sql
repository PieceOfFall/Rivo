CREATE SCHEMA demo;
CREATE TABLE demo.people (
    id integer PRIMARY KEY,
    name varchar(100) NOT NULL,
    active boolean NOT NULL DEFAULT true,
    score numeric(5, 2)
);
INSERT INTO demo.people VALUES (1, 'Ada', true, 98.10), (2, 'Z, "Z"', false, NULL), (3, '小明', true, 32.12);
CREATE INDEX people_name_idx ON demo.people(name);
CREATE VIEW demo.active_people AS SELECT * FROM demo.people WHERE active;
