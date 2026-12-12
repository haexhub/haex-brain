-- Applied by the CLI host only, before the numbered shared migrations.
--
-- The vault owns `known_devices`. The numbered files reference it from device-local tables, so
-- the CLI supplies this minimal stub and the shared SQL carries the same foreign keys in every
-- host. This file is not a numbered migration and is never included by the vault.
CREATE TABLE IF NOT EXISTS known_devices (
    vault_device_uuid TEXT PRIMARY KEY NOT NULL
);
