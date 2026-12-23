/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/cargo_const.h`: table of all default cargo types.

use crate::cargo_type::{CargoLabel, CargoType};
use crate::cargotype::{
    CargoClass, CargoClasses, CargoSpec, INVALID_CARGO_BITNUM, TownAcceptanceEffect,
};
use crate::landscape_type::{LandscapeType, NUM_LANDSCAPE};
use crate::sprites::{
    SPR_CARGO_BATTERIES, SPR_CARGO_BUBBLES, SPR_CARGO_CANDYFLOSS, SPR_CARGO_COAL, SPR_CARGO_COLA,
    SPR_CARGO_COPPER_ORE, SPR_CARGO_DIAMONDS, SPR_CARGO_FIZZY_DRINKS, SPR_CARGO_FOOD,
    SPR_CARGO_FRUIT, SPR_CARGO_GOLD, SPR_CARGO_GOODS, SPR_CARGO_GRAIN, SPR_CARGO_IRON_ORE,
    SPR_CARGO_LIVESTOCK, SPR_CARGO_MAIL, SPR_CARGO_MAIZE, SPR_CARGO_NOTHING, SPR_CARGO_OIL,
    SPR_CARGO_PAPER, SPR_CARGO_PASSENGERS, SPR_CARGO_PLASTIC, SPR_CARGO_RUBBER, SPR_CARGO_STEEL,
    SPR_CARGO_SUGAR, SPR_CARGO_SWEETS, SPR_CARGO_TOFFEE, SPR_CARGO_TOYS, SPR_CARGO_VALUABLES,
    SPR_CARGO_WATER, SPR_CARGO_WHEAT, SPR_CARGO_WOOD,
};
use crate::table::strings::{
    STR_ABBREV_BATTERIES, STR_ABBREV_BUBBLES, STR_ABBREV_CANDYFLOSS, STR_ABBREV_COAL,
    STR_ABBREV_COLA, STR_ABBREV_COPPER_ORE, STR_ABBREV_DIAMONDS, STR_ABBREV_FIZZY_DRINKS,
    STR_ABBREV_FOOD, STR_ABBREV_FRUIT, STR_ABBREV_GOLD, STR_ABBREV_GOODS, STR_ABBREV_GRAIN,
    STR_ABBREV_IRON_ORE, STR_ABBREV_LIVESTOCK, STR_ABBREV_MAIL, STR_ABBREV_MAIZE,
    STR_ABBREV_NOTHING, STR_ABBREV_OIL, STR_ABBREV_PAPER, STR_ABBREV_PASSENGERS,
    STR_ABBREV_PLASTIC, STR_ABBREV_RUBBER, STR_ABBREV_STEEL, STR_ABBREV_SUGAR, STR_ABBREV_SWEETS,
    STR_ABBREV_TOFFEE, STR_ABBREV_TOYS, STR_ABBREV_VALUABLES, STR_ABBREV_WATER, STR_ABBREV_WHEAT,
    STR_ABBREV_WOOD, STR_BAGS, STR_CARGO_PLURAL_BATTERIES, STR_CARGO_PLURAL_BUBBLES,
    STR_CARGO_PLURAL_CANDYFLOSS, STR_CARGO_PLURAL_COAL, STR_CARGO_PLURAL_COLA,
    STR_CARGO_PLURAL_COPPER_ORE, STR_CARGO_PLURAL_DIAMONDS, STR_CARGO_PLURAL_FIZZY_DRINKS,
    STR_CARGO_PLURAL_FOOD, STR_CARGO_PLURAL_FRUIT, STR_CARGO_PLURAL_GOLD, STR_CARGO_PLURAL_GOODS,
    STR_CARGO_PLURAL_GRAIN, STR_CARGO_PLURAL_IRON_ORE, STR_CARGO_PLURAL_LIVESTOCK,
    STR_CARGO_PLURAL_MAIL, STR_CARGO_PLURAL_MAIZE, STR_CARGO_PLURAL_NOTHING, STR_CARGO_PLURAL_OIL,
    STR_CARGO_PLURAL_PAPER, STR_CARGO_PLURAL_PASSENGERS, STR_CARGO_PLURAL_PLASTIC,
    STR_CARGO_PLURAL_RUBBER, STR_CARGO_PLURAL_STEEL, STR_CARGO_PLURAL_SUGAR,
    STR_CARGO_PLURAL_SWEETS, STR_CARGO_PLURAL_TOFFEE, STR_CARGO_PLURAL_TOYS,
    STR_CARGO_PLURAL_VALUABLES, STR_CARGO_PLURAL_WATER, STR_CARGO_PLURAL_WHEAT,
    STR_CARGO_PLURAL_WOOD, STR_CARGO_SINGULAR_BATTERY, STR_CARGO_SINGULAR_BUBBLE,
    STR_CARGO_SINGULAR_CANDYFLOSS, STR_CARGO_SINGULAR_COAL, STR_CARGO_SINGULAR_COLA,
    STR_CARGO_SINGULAR_COPPER_ORE, STR_CARGO_SINGULAR_DIAMOND, STR_CARGO_SINGULAR_FIZZY_DRINK,
    STR_CARGO_SINGULAR_FOOD, STR_CARGO_SINGULAR_FRUIT, STR_CARGO_SINGULAR_GOLD,
    STR_CARGO_SINGULAR_GOODS, STR_CARGO_SINGULAR_GRAIN, STR_CARGO_SINGULAR_IRON_ORE,
    STR_CARGO_SINGULAR_LIVESTOCK, STR_CARGO_SINGULAR_MAIL, STR_CARGO_SINGULAR_MAIZE,
    STR_CARGO_SINGULAR_NOTHING, STR_CARGO_SINGULAR_OIL, STR_CARGO_SINGULAR_PAPER,
    STR_CARGO_SINGULAR_PASSENGER, STR_CARGO_SINGULAR_PLASTIC, STR_CARGO_SINGULAR_RUBBER,
    STR_CARGO_SINGULAR_STEEL, STR_CARGO_SINGULAR_SUGAR, STR_CARGO_SINGULAR_SWEETS,
    STR_CARGO_SINGULAR_TOFFEE, STR_CARGO_SINGULAR_TOY, STR_CARGO_SINGULAR_VALUABLES,
    STR_CARGO_SINGULAR_WATER, STR_CARGO_SINGULAR_WHEAT, STR_CARGO_SINGULAR_WOOD, STR_CRATES,
    STR_ITEMS, STR_LITERS, STR_PASSENGERS, STR_QUANTITY_BATTERIES, STR_QUANTITY_BUBBLES,
    STR_QUANTITY_CANDYFLOSS, STR_QUANTITY_COAL, STR_QUANTITY_COLA, STR_QUANTITY_COPPER_ORE,
    STR_QUANTITY_DIAMONDS, STR_QUANTITY_FIZZY_DRINKS, STR_QUANTITY_FOOD, STR_QUANTITY_FRUIT,
    STR_QUANTITY_GOLD, STR_QUANTITY_GOODS, STR_QUANTITY_GRAIN, STR_QUANTITY_IRON_ORE,
    STR_QUANTITY_LIVESTOCK, STR_QUANTITY_MAIL, STR_QUANTITY_MAIZE, STR_QUANTITY_NOTHING,
    STR_QUANTITY_OIL, STR_QUANTITY_PAPER, STR_QUANTITY_PASSENGERS, STR_QUANTITY_PLASTIC,
    STR_QUANTITY_RUBBER, STR_QUANTITY_STEEL, STR_QUANTITY_SUGAR, STR_QUANTITY_SWEETS,
    STR_QUANTITY_TOFFEE, STR_QUANTITY_TOYS, STR_QUANTITY_VALUABLES, STR_QUANTITY_WATER,
    STR_QUANTITY_WHEAT, STR_QUANTITY_WOOD, STR_TONS,
};

/// `CargoClasses({...})`.
const fn cargo_classes(classes: &[CargoClass]) -> CargoClasses {
    let mut set = CargoClasses::EMPTY;
    let mut i = 0;
    while i < classes.len() {
        set = set.with(CargoClasses::from_element(classes[i]));
        i += 1;
    }
    set
}

/// The rows of the macro `MK`, each a `CargoSpec`. The parameters are the original's, in its order,
/// but for the string and sprite names, which it builds from a suffix: here `name`, `name_single`,
/// `units_volume`, `quantifier`, `abbrev` and `sprite`.
macro_rules! default_cargo {
    ($(($bt:expr, $label:ident, $colour:expr, $weight:expr, $mult:expr, $ip:expr, $td1:expr, $td2:expr,
        $freight:expr, $tae:ident, $name:expr, $name_single:expr, $str_volume:expr,
        $quantifier:expr, $abbrev:expr, $sprite:expr, [$($class:ident),*]),)*) => {
        [$(CargoSpec {
            label: CargoLabel::$label,
            bitnum: $bt,
            legend_colour: $colour,
            rating_colour: $colour,
            weight: $weight,
            multiplier: $mult,
            classes: cargo_classes(&[$(CargoClass::$class),*]),
            initial_payment: $ip,
            transit_periods: [$td1, $td2],
            is_freight: $freight,
            town_acceptance_effect: TownAcceptanceEffect::$tae,
            name: $name,
            name_single: $name_single,
            units_volume: $str_volume,
            quantifier: $quantifier,
            abbrev: $abbrev,
            sprite: $sprite,
            ..CargoSpec::DEFAULT
        },)*]
    };
}

/// `_default_cargo`: cargo types available by default.
const DEFAULT_CARGO: [CargoSpec; 35] = default_cargo! {
    (0, CT_PASSENGERS, 152, 1, 0x400, 3185, 0, 24, false, TAE_PASSENGERS,
        STR_CARGO_PLURAL_PASSENGERS, STR_CARGO_SINGULAR_PASSENGER, STR_PASSENGERS,
        STR_QUANTITY_PASSENGERS, STR_ABBREV_PASSENGERS, SPR_CARGO_PASSENGERS, [Passengers]),
    (1, CT_COAL, 6, 16, 0x100, 5916, 7, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_COAL, STR_CARGO_SINGULAR_COAL, STR_TONS,
        STR_QUANTITY_COAL, STR_ABBREV_COAL, SPR_CARGO_COAL, [Bulk, NonPotable]),
    (2, CT_MAIL, 15, 4, 0x200, 4550, 20, 90, false, TAE_MAIL,
        STR_CARGO_PLURAL_MAIL, STR_CARGO_SINGULAR_MAIL, STR_BAGS,
        STR_QUANTITY_MAIL, STR_ABBREV_MAIL, SPR_CARGO_MAIL, [Mail]),
    // Oil in temperate and arctic
    (3, CT_OIL, 174, 16, 0x100, 4437, 25, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_OIL, STR_CARGO_SINGULAR_OIL, STR_LITERS,
        STR_QUANTITY_OIL, STR_ABBREV_OIL, SPR_CARGO_OIL, [Liquid, NonPotable]),
    // Oil in subtropic
    (3, CT_OIL, 174, 16, 0x100, 4892, 25, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_OIL, STR_CARGO_SINGULAR_OIL, STR_LITERS,
        STR_QUANTITY_OIL, STR_ABBREV_OIL, SPR_CARGO_OIL, [Liquid, NonPotable]),
    (4, CT_LIVESTOCK, 208, 3, 0x100, 4322, 4, 18, true, TAE_NONE,
        STR_CARGO_PLURAL_LIVESTOCK, STR_CARGO_SINGULAR_LIVESTOCK, STR_ITEMS,
        STR_QUANTITY_LIVESTOCK, STR_ABBREV_LIVESTOCK, SPR_CARGO_LIVESTOCK, [PieceGoods, NonPotable]),
    (5, CT_GOODS, 194, 8, 0x200, 6144, 5, 28, true, TAE_GOODS,
        STR_CARGO_PLURAL_GOODS, STR_CARGO_SINGULAR_GOODS, STR_CRATES,
        STR_QUANTITY_GOODS, STR_ABBREV_GOODS, SPR_CARGO_GOODS, [Express]),
    (6, CT_GRAIN, 191, 16, 0x100, 4778, 4, 40, true, TAE_NONE,
        STR_CARGO_PLURAL_GRAIN, STR_CARGO_SINGULAR_GRAIN, STR_TONS,
        STR_QUANTITY_GRAIN, STR_ABBREV_GRAIN, SPR_CARGO_GRAIN, [Bulk, Potable]),
    (6, CT_WHEAT, 191, 16, 0x100, 4778, 4, 40, true, TAE_NONE,
        STR_CARGO_PLURAL_WHEAT, STR_CARGO_SINGULAR_WHEAT, STR_TONS,
        STR_QUANTITY_WHEAT, STR_ABBREV_WHEAT, SPR_CARGO_WHEAT, [Bulk, Potable]),
    (6, CT_MAIZE, 191, 16, 0x100, 4322, 4, 40, true, TAE_NONE,
        STR_CARGO_PLURAL_MAIZE, STR_CARGO_SINGULAR_MAIZE, STR_TONS,
        STR_QUANTITY_MAIZE, STR_ABBREV_MAIZE, SPR_CARGO_MAIZE, [Bulk, Potable]),
    // Wood in temperate and arctic
    (7, CT_WOOD, 84, 16, 0x100, 5005, 15, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_WOOD, STR_CARGO_SINGULAR_WOOD, STR_TONS,
        STR_QUANTITY_WOOD, STR_ABBREV_WOOD, SPR_CARGO_WOOD, [PieceGoods]),
    // Wood in subtropic
    (7, CT_WOOD, 84, 16, 0x100, 7964, 15, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_WOOD, STR_CARGO_SINGULAR_WOOD, STR_TONS,
        STR_QUANTITY_WOOD, STR_ABBREV_WOOD, SPR_CARGO_WOOD, [PieceGoods]),
    (8, CT_IRON_ORE, 184, 16, 0x100, 5120, 9, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_IRON_ORE, STR_CARGO_SINGULAR_IRON_ORE, STR_TONS,
        STR_QUANTITY_IRON_ORE, STR_ABBREV_IRON_ORE, SPR_CARGO_IRON_ORE, [Bulk, NonPotable]),
    (9, CT_STEEL, 10, 16, 0x100, 5688, 7, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_STEEL, STR_CARGO_SINGULAR_STEEL, STR_TONS,
        STR_QUANTITY_STEEL, STR_ABBREV_STEEL, SPR_CARGO_STEEL, [PieceGoods]),
    (10, CT_VALUABLES, 202, 2, 0x100, 7509, 1, 32, true, TAE_NONE,
        STR_CARGO_PLURAL_VALUABLES, STR_CARGO_SINGULAR_VALUABLES, STR_BAGS,
        STR_QUANTITY_VALUABLES, STR_ABBREV_VALUABLES, SPR_CARGO_VALUABLES, [Armoured]),
    (10, CT_GOLD, 202, 8, 0x100, 5802, 10, 40, true, TAE_NONE,
        STR_CARGO_PLURAL_GOLD, STR_CARGO_SINGULAR_GOLD, STR_BAGS,
        STR_QUANTITY_GOLD, STR_ABBREV_GOLD, SPR_CARGO_GOLD, [Armoured]),
    (10, CT_DIAMONDS, 202, 2, 0x100, 5802, 10, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_DIAMONDS, STR_CARGO_SINGULAR_DIAMOND, STR_BAGS,
        STR_QUANTITY_DIAMONDS, STR_ABBREV_DIAMONDS, SPR_CARGO_DIAMONDS, [Armoured]),
    (11, CT_PAPER, 10, 16, 0x100, 5461, 7, 60, true, TAE_NONE,
        STR_CARGO_PLURAL_PAPER, STR_CARGO_SINGULAR_PAPER, STR_TONS,
        STR_QUANTITY_PAPER, STR_ABBREV_PAPER, SPR_CARGO_PAPER, [PieceGoods]),
    (12, CT_FOOD, 48, 16, 0x100, 5688, 0, 30, true, TAE_FOOD,
        STR_CARGO_PLURAL_FOOD, STR_CARGO_SINGULAR_FOOD, STR_TONS,
        STR_QUANTITY_FOOD, STR_ABBREV_FOOD, SPR_CARGO_FOOD, [Express, Refrigerated, Potable]),
    (13, CT_FRUIT, 208, 16, 0x100, 4209, 0, 15, true, TAE_NONE,
        STR_CARGO_PLURAL_FRUIT, STR_CARGO_SINGULAR_FRUIT, STR_TONS,
        STR_QUANTITY_FRUIT, STR_ABBREV_FRUIT, SPR_CARGO_FRUIT, [Bulk, Refrigerated, Potable]),
    (14, CT_COPPER_ORE, 184, 16, 0x100, 4892, 12, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_COPPER_ORE, STR_CARGO_SINGULAR_COPPER_ORE, STR_TONS,
        STR_QUANTITY_COPPER_ORE, STR_ABBREV_COPPER_ORE, SPR_CARGO_COPPER_ORE, [Bulk, NonPotable]),
    (15, CT_WATER, 10, 16, 0x100, 4664, 20, 80, true, TAE_WATER,
        STR_CARGO_PLURAL_WATER, STR_CARGO_SINGULAR_WATER, STR_LITERS,
        STR_QUANTITY_WATER, STR_ABBREV_WATER, SPR_CARGO_WATER, [Liquid, Potable]),
    (16, CT_RUBBER, 6, 16, 0x100, 4437, 2, 20, true, TAE_NONE,
        STR_CARGO_PLURAL_RUBBER, STR_CARGO_SINGULAR_RUBBER, STR_LITERS,
        STR_QUANTITY_RUBBER, STR_ABBREV_RUBBER, SPR_CARGO_RUBBER, [Liquid, NonPotable]),
    (17, CT_SUGAR, 6, 16, 0x100, 4437, 20, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_SUGAR, STR_CARGO_SINGULAR_SUGAR, STR_TONS,
        STR_QUANTITY_SUGAR, STR_ABBREV_SUGAR, SPR_CARGO_SUGAR, [Bulk, Potable]),
    (18, CT_TOYS, 174, 2, 0x100, 5574, 25, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_TOYS, STR_CARGO_SINGULAR_TOY, STR_ITEMS,
        STR_QUANTITY_TOYS, STR_ABBREV_TOYS, SPR_CARGO_TOYS, [PieceGoods]),
    (19, CT_BATTERIES, 208, 4, 0x100, 4322, 2, 30, true, TAE_NONE,
        STR_CARGO_PLURAL_BATTERIES, STR_CARGO_SINGULAR_BATTERY, STR_ITEMS,
        STR_QUANTITY_BATTERIES, STR_ABBREV_BATTERIES, SPR_CARGO_BATTERIES, [PieceGoods]),
    (20, CT_CANDY, 194, 5, 0x200, 6144, 8, 40, true, TAE_GOODS,
        STR_CARGO_PLURAL_SWEETS, STR_CARGO_SINGULAR_SWEETS, STR_BAGS,
        STR_QUANTITY_SWEETS, STR_ABBREV_SWEETS, SPR_CARGO_SWEETS, [Express]),
    (21, CT_TOFFEE, 191, 16, 0x100, 4778, 14, 60, true, TAE_NONE,
        STR_CARGO_PLURAL_TOFFEE, STR_CARGO_SINGULAR_TOFFEE, STR_TONS,
        STR_QUANTITY_TOFFEE, STR_ABBREV_TOFFEE, SPR_CARGO_TOFFEE, [Bulk]),
    (22, CT_COLA, 84, 16, 0x100, 4892, 5, 75, true, TAE_NONE,
        STR_CARGO_PLURAL_COLA, STR_CARGO_SINGULAR_COLA, STR_LITERS,
        STR_QUANTITY_COLA, STR_ABBREV_COLA, SPR_CARGO_COLA, [Liquid]),
    (23, CT_COTTON_CANDY, 184, 16, 0x100, 5005, 10, 25, true, TAE_NONE,
        STR_CARGO_PLURAL_CANDYFLOSS, STR_CARGO_SINGULAR_CANDYFLOSS, STR_TONS,
        STR_QUANTITY_CANDYFLOSS, STR_ABBREV_CANDYFLOSS, SPR_CARGO_CANDYFLOSS, [Bulk]),
    (24, CT_BUBBLES, 10, 1, 0x100, 5077, 20, 80, true, TAE_NONE,
        STR_CARGO_PLURAL_BUBBLES, STR_CARGO_SINGULAR_BUBBLE, STR_ITEMS,
        STR_QUANTITY_BUBBLES, STR_ABBREV_BUBBLES, SPR_CARGO_BUBBLES, [PieceGoods]),
    (25, CT_PLASTIC, 202, 16, 0x100, 4664, 30, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_PLASTIC, STR_CARGO_SINGULAR_PLASTIC, STR_LITERS,
        STR_QUANTITY_PLASTIC, STR_ABBREV_PLASTIC, SPR_CARGO_PLASTIC, [Liquid]),
    (26, CT_FIZZY_DRINKS, 48, 2, 0x100, 6250, 30, 50, true, TAE_FOOD,
        STR_CARGO_PLURAL_FIZZY_DRINKS, STR_CARGO_SINGULAR_FIZZY_DRINK, STR_ITEMS,
        STR_QUANTITY_FIZZY_DRINKS, STR_ABBREV_FIZZY_DRINKS, SPR_CARGO_FIZZY_DRINKS, [PieceGoods]),
    // Void slot in temperate
    (INVALID_CARGO_BITNUM, CT_INVALID, 1, 0, 0x100, 5688, 0, 30, true, TAE_NONE,
        STR_CARGO_PLURAL_NOTHING, STR_CARGO_SINGULAR_NOTHING, STR_TONS,
        STR_QUANTITY_NOTHING, STR_ABBREV_NOTHING, SPR_CARGO_NOTHING, []),
    // Void slot in arctic
    (INVALID_CARGO_BITNUM, CT_INVALID, 184, 0, 0x100, 5120, 9, 255, true, TAE_NONE,
        STR_CARGO_PLURAL_NOTHING, STR_CARGO_SINGULAR_NOTHING, STR_TONS,
        STR_QUANTITY_NOTHING, STR_ABBREV_NOTHING, SPR_CARGO_NOTHING, []),
};

/// `std::variant<CargoLabel, int>`: a default cargo by its label or by its index.
#[derive(Clone, Copy)]
enum DefaultCargo {
    Label(CargoLabel),
    Index(usize),
}
use DefaultCargo::{Index, Label};

/// `_default_climate_cargo`: table of cargo types available in each climate, by default.
const DEFAULT_CLIMATE_CARGO: [[DefaultCargo; CargoType::NUM_ORIGINAL_CARGO.base() as usize];
    NUM_LANDSCAPE as usize] = [
    [
        Label(CargoLabel::CT_PASSENGERS),
        Label(CargoLabel::CT_COAL),
        Label(CargoLabel::CT_MAIL),
        Label(CargoLabel::CT_OIL),
        Label(CargoLabel::CT_LIVESTOCK),
        Label(CargoLabel::CT_GOODS),
        Label(CargoLabel::CT_GRAIN),
        Label(CargoLabel::CT_WOOD),
        Label(CargoLabel::CT_IRON_ORE),
        Label(CargoLabel::CT_STEEL),
        Label(CargoLabel::CT_VALUABLES),
        Index(33),
    ],
    [
        Label(CargoLabel::CT_PASSENGERS),
        Label(CargoLabel::CT_COAL),
        Label(CargoLabel::CT_MAIL),
        Label(CargoLabel::CT_OIL),
        Label(CargoLabel::CT_LIVESTOCK),
        Label(CargoLabel::CT_GOODS),
        Label(CargoLabel::CT_WHEAT),
        Label(CargoLabel::CT_WOOD),
        Index(34),
        Label(CargoLabel::CT_PAPER),
        Label(CargoLabel::CT_GOLD),
        Label(CargoLabel::CT_FOOD),
    ],
    [
        Label(CargoLabel::CT_PASSENGERS),
        Label(CargoLabel::CT_RUBBER),
        Label(CargoLabel::CT_MAIL),
        Index(4),
        Label(CargoLabel::CT_FRUIT),
        Label(CargoLabel::CT_GOODS),
        Label(CargoLabel::CT_MAIZE),
        Index(11),
        Label(CargoLabel::CT_COPPER_ORE),
        Label(CargoLabel::CT_WATER),
        Label(CargoLabel::CT_DIAMONDS),
        Label(CargoLabel::CT_FOOD),
    ],
    [
        Label(CargoLabel::CT_PASSENGERS),
        Label(CargoLabel::CT_SUGAR),
        Label(CargoLabel::CT_MAIL),
        Label(CargoLabel::CT_TOYS),
        Label(CargoLabel::CT_BATTERIES),
        Label(CargoLabel::CT_CANDY),
        Label(CargoLabel::CT_TOFFEE),
        Label(CargoLabel::CT_COLA),
        Label(CargoLabel::CT_COTTON_CANDY),
        Label(CargoLabel::CT_BUBBLES),
        Label(CargoLabel::CT_PLASTIC),
        Label(CargoLabel::CT_FIZZY_DRINKS),
    ],
];

/// `std::visit(visitor{}, _default_climate_cargo[l][slot])`: the default cargo of a climate's slot.
pub(crate) fn default_climate_cargo(l: LandscapeType, slot: CargoType) -> &'static CargoSpec {
    match DEFAULT_CLIMATE_CARGO[usize::from(l.to_underlying())][usize::from(slot.base())] {
        // Copy the default cargo by index.
        Index(index) => &DEFAULT_CARGO[index],
        // Search for label in default cargo types and copy if found.
        Label(label) => match DEFAULT_CARGO.iter().find(|cs| cs.label == label) {
            Some(found) => found,
            // Index or label is invalid, this should not happen.
            None => crate::services_assert::not_reached(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{CargoSpec, CargoType, DEFAULT_CARGO, LandscapeType, default_climate_cargo};
    use crate::oracle;

    /// Every member of `cs`, in declaration order.
    fn members(cs: &CargoSpec) -> [i64; 24] {
        [
            cs.label.base().into(),
            cs.bitnum.into(),
            cs.legend_colour.into(),
            cs.rating_colour.into(),
            cs.weight.into(),
            cs.multiplier.into(),
            cs.classes.base().into(),
            cs.initial_payment.into(),
            cs.transit_periods[0].into(),
            cs.transit_periods[1].into(),
            cs.is_freight.into(),
            cs.town_acceptance_effect.to_underlying().into(),
            cs.town_production_effect.to_underlying().into(),
            cs.town_production_multiplier.into(),
            cs.callback_mask.base().into(),
            cs.name.base().into(),
            cs.name_single.base().into(),
            cs.units_volume.base().into(),
            cs.quantifier.base().into(),
            cs.abbrev.base().into(),
            cs.sprite.into(),
            (!cs.grffile.is_null()).into(),
            (!cs.group.is_null()).into(),
            cs.current_payment,
        ]
    }

    /// Every default cargo, and the one each climate copies into each slot.
    #[test]
    fn default_tables_match_original() {
        let oracle = oracle::parse(include_str!("cargo_const-oracle.txt"));
        let row = |index: usize, cs: &CargoSpec| {
            let members = members(cs).map(|member| member.to_string());
            (
                format!("cargo {index}"),
                format!("{index} {}", members.join(" ")),
            )
        };
        let cargoes = DEFAULT_CARGO.iter().enumerate().map(|(i, cs)| row(i, cs));
        assert_eq!(oracle::check(&oracle, "cargo", cargoes), 35);

        let climates = (0..4_u8).flat_map(|l| (0..12_u8).map(move |slot| (l, slot)));
        let climates = climates.map(|(l, slot)| {
            let cs = default_climate_cargo(
                LandscapeType::from_underlying(l),
                CargoType::from_base(slot),
            );
            let row = DEFAULT_CARGO
                .iter()
                .position(|row| members(row) == members(cs))
                .expect("a default cargo");
            let inputs = format!("{l} {slot}");
            let output = format!("{inputs} {row}");
            (inputs, output)
        });
        assert_eq!(oracle::check(&oracle, "climate", climates), 48);
    }
}
