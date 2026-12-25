/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file 32bpp_simple.hpp Simple 32 bpp blitter. */

#ifndef BLITTER_32BPP_SIMPLE_HPP
#define BLITTER_32BPP_SIMPLE_HPP

#include "32bpp_base.hpp"

/** The most trivial 32 bpp blitter (without palette animation), which is in Rust, for the C++ classes that extend it. */
class Blitter_32bppSimple : public Blitter_32bppBase {
public:
	explicit Blitter_32bppSimple(OpenTTDBlitterKind kind = OpenTTDBlitterKind::Bpp32Simple) : Blitter_32bppBase(kind) {}
};

#endif /* BLITTER_32BPP_SIMPLE_HPP */
