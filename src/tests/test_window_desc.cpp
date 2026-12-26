/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file test_window_desc.cpp Test WindowDescs for valid widget parts. */

#include "../stdafx.h"

#include "../3rdparty/catch2/catch.hpp"

#include "mock_environment.h"

#include "../rust/string_services.h"
#include "../window_gui.h"

#include "../safeguards.h"

/**
 * Name a description for the report of a failure.
 * @param entry The description.
 * @return The source file, and the place of the description in it.
 */
static std::string Name(const OpenTTDWindowDescEntry &entry)
{
	return fmt::format("{}#{}", RustByteSpanView(entry.file), entry.place);
}

/**
 * Get the parts of the widget tree of a description.
 * @param desc The description.
 * @return The parts.
 */
static std::span<const NWidgetPart> Parts(const OpenTTDWindowDesc &desc)
{
	return {desc.nwid_parts, desc.nwid_part_count};
}

class WindowDescTestsFixture {
private:
	MockEnvironment &mock = MockEnvironment::Instance();
};


/** A description that is ported moves to RUST_WINDOW_DESCS; one that is only deleted is missing here. */
TEST_CASE("WindowDesc - number")
{
	CHECK(WindowDescs().size() == 163);
}

TEST_CASE("WindowDesc - ini_key uniqueness")
{
	std::set<std::string_view> seen;

	for (const OpenTTDWindowDescEntry &entry : WindowDescs()) {
		const std::string_view ini_key = RustByteSpanView(entry.desc->ini_key);

		if (ini_key.empty()) continue;

		CAPTURE(ini_key);
		CHECK((seen.find(ini_key) == std::end(seen)));

		seen.insert(ini_key);
	}
}

TEST_CASE("WindowDesc - ini_key validity")
{
	const OpenTTDWindowDescEntry entry = GENERATE(from_range(WindowDescs()));
	const OpenTTDWindowDesc &window_desc = *entry.desc;

	bool has_inikey = window_desc.ini_key.size != 0;
	bool has_widget = std::ranges::any_of(Parts(window_desc), [](const NWidgetPart &part) { return part.type == WWT_DEFSIZEBOX || part.type == WWT_STICKYBOX; });

	INFO(Name(entry));
	CAPTURE(has_inikey);
	CAPTURE(has_widget);

	CHECK((has_widget == has_inikey));
}

/**
 * Test if a NWidgetTree is properly closed, meaning the number of container-type parts matches the number of
 * EndContainer() parts.
 * @param nwid_parts Span of nested widget parts.
 * @return True iff nested tree is properly closed.
 */
static bool IsNWidgetTreeClosed(std::span<const NWidgetPart> nwid_parts)
{
	int depth = 0;
	for (const auto nwid : nwid_parts) {
		if (IsContainerWidgetType(nwid.type)) ++depth;
		if (nwid.type == WPT_ENDCONTAINER) --depth;
	}
	return depth == 0;
}

TEST_CASE("WindowDesc - NWidgetParts properly closed")
{
	const OpenTTDWindowDescEntry entry = GENERATE(from_range(WindowDescs()));
	const OpenTTDWindowDesc &window_desc = *entry.desc;

	INFO(Name(entry));

	CHECK(IsNWidgetTreeClosed(Parts(window_desc)));
}

TEST_CASE_METHOD(WindowDescTestsFixture, "WindowDesc - NWidgetPart validity")
{
	const OpenTTDWindowDescEntry entry = GENERATE(from_range(WindowDescs()));
	const OpenTTDWindowDesc &window_desc = *entry.desc;

	INFO(Name(entry));

	NWidgetStacked *shade_select = nullptr;
	std::unique_ptr<NWidgetBase> root = nullptr;

	REQUIRE_NOTHROW(root = MakeWindowNWidgetTree(Parts(window_desc), &shade_select));
	CHECK((root != nullptr));
}
