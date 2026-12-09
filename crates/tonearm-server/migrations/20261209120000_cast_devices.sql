CREATE TABLE cast_devices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    receiver_id TEXT NOT NULL UNIQUE,
    address TEXT NOT NULL,
    device TEXT NOT NULL,
    label TEXT
) STRICT;
CREATE UNIQUE INDEX cast_device_address ON cast_devices(address);
