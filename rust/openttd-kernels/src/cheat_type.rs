/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types related to cheating, from `cheat_type.h`.

crate::abi::shared_records! {
    fn abi_record;
    /// `Cheat`: info about each of the cheats.
    #[derive(Clone, Copy, Debug)]
    "Cheat" ["cheat"] => pub struct Cheat {
        /// Has this cheat been used before?
        pub been_used: bool,
        /// Tells if the bool cheat is active or not.
        pub value: bool,
    }
    /// `Cheats`. WARNING! Do _not_ remove entries in Cheats struct or change the order of the
    /// existing ones! Would break downward compatibility. Only add new entries at the end of
    /// the struct!
    #[derive(Clone, Copy, Debug)]
    "Cheats" ["cheat"] => pub struct Cheats {
        /// Dynamite industries, objects.
        pub magic_bulldozer: Cheat,
        /// Change to another company.
        pub switch_company: Cheat,
        /// Get rich or poor.
        pub money: Cheat,
        /// Allow tunnels that cross each other.
        pub crossing_tunnels: Cheat,
        /// No jet will crash on small airports anymore.
        pub no_jetcrash: Cheat,
        /// Changes date ingame.
        pub change_date: Cheat,
        /// Setup raw-material production in game.
        pub setup_prod: Cheat,
        /// Edit the maximum heightlevel; this is a cheat because of the fact that it needs to
        /// reset `NewGRF` game state and doing so as a simple configuration breaks the
        /// expectation of many.
        pub edit_max_hl: Cheat,
        /// Fix station ratings at 100%.
        pub station_rating: Cheat,
    }
}

impl Cheat {
    /// `Cheat{}`: neither used nor active.
    const NONE: Self = Self {
        been_used: false,
        value: false,
    };
}

impl Cheats {
    /// `Cheats{}`: every cheat unused and inactive.
    pub(crate) const NONE: Self = Self {
        magic_bulldozer: Cheat::NONE,
        switch_company: Cheat::NONE,
        money: Cheat::NONE,
        crossing_tunnels: Cheat::NONE,
        no_jetcrash: Cheat::NONE,
        change_date: Cheat::NONE,
        setup_prod: Cheat::NONE,
        edit_max_hl: Cheat::NONE,
        station_rating: Cheat::NONE,
    };
}
