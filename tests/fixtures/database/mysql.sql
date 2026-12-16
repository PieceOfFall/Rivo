CREATE TABLE people (
    id integer PRIMARY KEY,
    name varchar(100) NOT NULL,
    active boolean NOT NULL DEFAULT true,
    score decimal(5, 2)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
INSERT INTO people VALUES (1, 'Ada', true, 98.10), (2, 'Z, "Z"', false, NULL), (3, '小明', true, 32.12);
CREATE INDEX people_name_idx ON people(name);
CREATE VIEW active_people AS SELECT * FROM people WHERE active;
