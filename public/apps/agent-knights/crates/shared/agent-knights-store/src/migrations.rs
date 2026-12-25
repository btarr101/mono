pub const SCHEMA_VERSION: u32 = 5;

pub struct Migration {
    pub version: u32,
    pub sqlite: &'static str,
    pub postgres: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sqlite: include_str!("../migrations/0001_init.sql"),
        postgres: include_str!("../migrations/postgres/0001_init.sql"),
    },
    Migration {
        version: 2,
        sqlite: include_str!("../migrations/0002_message_round.sql"),
        postgres: include_str!("../migrations/postgres/0002_message_round.sql"),
    },
    Migration {
        version: 3,
        sqlite: include_str!("../migrations/0003_action_simulator_revision.sql"),
        postgres: include_str!("../migrations/postgres/0003_action_simulator_revision.sql"),
    },
    Migration {
        version: 4,
        sqlite: include_str!("../migrations/0004_timeline_sequences.sql"),
        postgres: include_str!("../migrations/postgres/0004_timeline_sequences.sql"),
    },
    Migration {
        version: 5,
        sqlite: include_str!("../migrations/0005_message_audio.sql"),
        postgres: include_str!("../migrations/postgres/0005_message_audio.sql"),
    },
];
