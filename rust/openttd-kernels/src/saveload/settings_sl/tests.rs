/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the settings a network client keeps.

use super::*;
use crate::saveload::test_codec::{TestCodec, riff};
use crate::test_kit::leak;

extern "C" fn yes() -> bool {
    true
}
extern "C" fn no() -> bool {
    false
}

/// `OPTS` of version 100 holds a currency between two other settings. A network client skips its
/// byte and keeps its own currency, as `NoNetworkSync` asks; a server loads it.
#[test]
fn a_network_client_keeps_its_own_unsynchronised_settings() {
    // `diff_custom`, `diff_level`, `locale.currency`, `units`, `game_creation.town_name`,
    // `game_creation.landscape`, a byte of no setting, `vehicle.road_side`.
    let chunk = riff(&[&[0; 36][..], &[3, 9, 0, 4, 2, 0xEE, 0]].concat());
    let codec = TestCodec::new(SaveLoadVersion(100));
    let game = settings_game();
    for (network_server, currency) in [(no as extern "C" fn() -> bool, 5), (yes, 9)] {
        let services = leak(crate::settings_table::Services {
            company: leak(crate::company::Services {
                finance: leak(crate::company::FinanceServices {
                    networking: yes,
                    ..crate::test_tables::FINANCE
                }),
                network_server,
                ..crate::test_tables::COMPANY
            }),
            ..crate::test_tables::SETTINGS
        });
        let _services = crate::settings_table::SERVICES.guard(services);
        game.locale.currency.set(5);
        game.game_creation.town_name.set(0);
        game.vehicle.road_side.set(1);
        let loaded = codec.load(&OPTS, &chunk);
        assert_eq!((loaded.status, loaded.unread), (Ok(()), 1));
        assert_eq!(game.locale.currency.get(), currency);
        assert_eq!(game.game_creation.town_name.get(), 4);
        assert_eq!(game.vehicle.road_side.get(), 0);
    }
}
