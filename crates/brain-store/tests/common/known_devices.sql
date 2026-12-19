-- The `known_devices` table of the tests, created before the numbered shared migrations.
--
-- The vault owns `known_devices` and creates it in a migration of its own that sorts before every
-- brain migration. The numbered files reference it from device-scoped tables, so the tests of
-- brain-store and brain-kb create this minimal table first, from this one file.
CREATE TABLE IF NOT EXISTS known_devices (
    vault_device_uuid TEXT PRIMARY KEY NOT NULL
);
