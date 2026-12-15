ALTER TABLE drops_accepted DROP CONSTRAINT drops_accepted_user_id_fkey;
ALTER TABLE index_games_users DROP CONSTRAINT index_games_users_user_id_fkey;

DROP TABLE users, users_roles, notifications;