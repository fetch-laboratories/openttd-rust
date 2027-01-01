/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file viewport_services.cpp Faces of `viewport/highlight.rs` that need complete station/waypoint types. Retired in #1516 PR 1b. */
#include "../stdafx.h"
#include "../station_base.h"
#include "../viewport_func.h"
#include "../waypoint_base.h"
#include "../safeguards.h"

/** The record of a station or waypoint that is highlighted; null stays null. */
static const OpenTTDBaseStation *RecordOrNull(const BaseStation *st) { return st == nullptr ? nullptr : &st->Record(); }

/* The faces of `viewport/highlight.rs` that take a station or waypoint. */
void SetViewportCatchmentStation(const Station *st, bool sel) { openttd_rust_set_viewport_catchment_station(RecordOrNull(st), sel); }
void SetViewportCatchmentWaypoint(const Waypoint *wp, bool sel) { openttd_rust_set_viewport_catchment_waypoint(RecordOrNull(wp), sel); }
