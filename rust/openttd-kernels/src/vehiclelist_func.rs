/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions from `vehiclelist_func.h` for generating vehicle lists.
use crate::order_type::OrderListID;
use crate::orders::{OrderListRef, OrderView};
use crate::station_service::Links;
use crate::vehicle::VehicleRef;

/// `FindVehiclesWithOrder`: find vehicles matching an order. This can be used, e.g. to find
/// all vehicles that stop at a particular station. `veh_pred` is called only for the first
/// vehicle using the order list; `veh_func` is called for each vehicle that matches both
/// vehicle and order predicates.
#[allow(
    unsafe_code,
    reason = "Reads the vehicle table the links' resolver names, and takes a live order list's first shared vehicle unchecked, as the original does."
)]
pub(crate) fn find_vehicles_with_order(
    links: &Links,
    mut veh_pred: impl FnMut(VehicleRef) -> bool,
    mut ord_pred: impl FnMut(OrderView<'_>) -> bool,
    mut veh_func: impl FnMut(VehicleRef),
) {
    // SAFETY: The links' vehicle resolver is installed for every entry that holds the links.
    let orders = unsafe { &*links.vehicle_resolver }.vehicle.orders();
    // `OrderList::Iterate()`: each ID below the pool's size, which is at most `End()`.
    for id in (OrderListID::BEGIN.base()..OrderListID::END.base())
        .take((links.order_pool_size)())
        .map(OrderListID::from_base)
    {
        let shell = (links.order_list)(id.base());
        if shell.is_null() {
            continue;
        }
        let orderlist = OrderListRef::of(shell.cast(), orders);

        /* We assume all vehicles sharing an order list match the condition. */
        // SAFETY: A live order list has a first shared vehicle, which the original passes on
        // unchecked.
        let mut v = unsafe {
            orderlist
                .get_first_shared_vehicle(orders)
                .unwrap_unchecked()
        };
        if !veh_pred(v) {
            continue;
        }

        /* Vehicle is a candidate, search for a matching order. */
        for index in 0..orderlist.len() {
            if !ord_pred(orderlist.order(index).view()) {
                continue;
            }

            /* An order matches, we can add all shared vehicles to the list. */
            loop {
                veh_func(v);
                match crate::orders::next_shared(v, orders) {
                    Some(next) => v = next,
                    None => break,
                }
            }
            break;
        }
    }
}
