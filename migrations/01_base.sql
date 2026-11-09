CREATE TABLE users
(
    id         BIGINT PRIMARY KEY,
    username   TEXT,
    firstname  TEXT NOT NULL,
    reputation INT NOT NULL DEFAULT 0,
    bio        TEXT,
    banned     BOOL NOT NULL DEFAULT FALSE
);

CREATE TABLE users_roles
(
    user_id BIGINT NOT NULL
        REFERENCES users (id) ON DELETE CASCADE,
    role INT NOT NULL,
    PRIMARY KEY (user_id, role)
);

CREATE TABLE drops
(
    id  INT NOT NULL
        PRIMARY KEY
        GENERATED ALWAYS AS IDENTITY,
    link TEXT NOT NULL,
    description TEXT
);

CREATE TABLE drops_accepted
(
    user_id BIGINT NOT NULL
        REFERENCES users (id) ON DELETE CASCADE,
    drop_id INT NOT NULL
        REFERENCES drops (id) ON DELETE CASCADE,

    PRIMARY KEY (user_id, drop_id)
);

CREATE TABLE index_games (
    id INT PRIMARY KEY
);

CREATE TABLE index_games_users (
   user_id BIGINT NOT NULL
       REFERENCES users (id) ON DELETE CASCADE,
   game_id INT NOT NULL
       REFERENCES index_games (id) ON DELETE CASCADE,

   PRIMARY KEY (user_id, game_id)
);