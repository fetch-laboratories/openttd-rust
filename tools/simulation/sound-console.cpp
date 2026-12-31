/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file sound-console.cpp The sounds of base sets and NewGRFs, and the mixer's output. */
#include "stdafx.h"
#include "airport.h"
#include "airport_cmd.h"
#include "command_func.h"
#include "company_base.h"
#include "company_func.h"
#include "console_func.h"
#include "console_internal.h"
#include "base_media_music.h"
#include "base_media_sounds.h"
#include "core/backup_type.hpp"
#include "core/format.hpp"
#include "dock_cmd.h"
#include "landscape.h"
#include "map_func.h"
#include "mixer.h"
#include "music/midifile.hpp"
#include "newgrf_roadstop.h"
#include "newgrf_station.h"
#include "rail_cmd.h"
#include "road_cmd.h"
#include "settings_type.h"
#include "sound_func.h"
#include "station_cmd.h"
#include "string_func.h"
#include "terraform_cmd.h"
#include "tile_map.h"
#include "tunnelbridge_cmd.h"
#include "viewport_func.h"
#include "viewport_type.h"
#include "water_cmd.h"
#include "waypoint_cmd.h"
#include "window_func.h"
#include "window_gui.h"
#include "zoom_func.h"
#include "table/strings.h"
#include "sound-pool-fixture.hpp"

static constexpr uint BLOCK = 1024;
static constexpr uint SILENT_BLOCKS = 3; ///< No sound of the scenario is silent for so long.
static constexpr uint MAX_BLOCKS = 3000;

/** The mixer's output, as a driver takes it: a checksum over it, its first values that are not 0, and its extremes. */
struct Output {
	uint64_t hash = 0xCBF29CE484222325;
	uint blocks = 0;
	int low = 0;
	int high = 0;
	std::string first;
	uint shown = 0;

	/** Mix one block. @return Whether anything is heard in it. */
	bool Mix(uint samples = BLOCK)
	{
		std::vector<int16_t> buffer(2 * samples, 0x5555);
		MxMixSamples(buffer.data(), samples);
		this->blocks++;
		bool heard = false;
		for (int16_t value : buffer) {
			this->hash = (this->hash ^ static_cast<uint16_t>(value)) * 0x100000001B3;
			this->low = std::min<int>(this->low, value);
			this->high = std::max<int>(this->high, value);
			if (value == 0) continue;
			heard = true;
			if (this->shown < 6) {
				this->first += fmt::format(" {}", value);
				this->shown++;
			}
		}
		return heard;
	}

	/** Mix until every sound has ended. */
	void Drain()
	{
		for (uint silent = 0; silent < SILENT_BLOCKS && this->blocks < MAX_BLOCKS;) silent = this->Mix() ? 0 : silent + 1;
	}

	std::string Text() const { return fmt::format("{} {:016x} {} {}{}", this->blocks, this->hash, this->low, this->high, this->first); }
};

static void Entry(std::string_view set, SoundID id)
{
	size_t before = GetSoundPoolAllocatedMemory();
	SndPlayFx(id);
	Output output;
	output.Drain();
	const SoundEntry &sound = *GetSound(id);
	fmt::print(stderr, "SOUND play {} {} {} {} {} {} {} {} {} {} {}\n", set, id, sound.rate, sound.bits_per_sample, sound.channels, sound.volume, sound.priority,
		sound.grf_container_ver, sound.file == nullptr, GetSoundPoolAllocatedMemory() - before, output.Text());
}

/** The set's name, a function in the candidate alone. */
static std::string_view NameOf(const auto &set)
{
	if constexpr (requires { set.Name(); }) {
		return set.Name();
	} else {
		return set.name;
	}
}

/** The name of the configured set. */
static std::string_view ConfiguredSet()
{
#ifdef WITH_RUST
	return RustBytesView(_base_sounds_ini_set);
#else
	return BaseSounds::ini_set;
#endif
}

/** Use the set with the name, whose place in the list depends on the order of the folder. */
static void UseSet(std::string_view name)
{
	for (int i = 0; i < BaseSounds::GetNumSets(); i++) {
		if (NameOf(*BaseSounds::GetSet(i)) != name) continue;
		ChangeSoundSet(i);
		fmt::print(stderr, "SOUND set {} {}\n", name, BaseSounds::GetIndexOfUsedSet() == i && ConfiguredSet() == name);
		return;
	}
	fmt::print(stderr, "SOUND set {} is missing\n", name);
}

/** The pool's sounds that differ from the others: eight and sixteen bits, odd rates, an Opus stream and the long one. */
static const SoundID CHOSEN[] = {
	39, /* The first of the bank: a wave with 8 bits. */
	40, /* The second, with 16 bits. */
	0,  /* The third, with an odd rate. */
	1,  /* The fourth, with a higher rate. */
};
static const SoundID LONG = 21;

static void Rates()
{
	for (uint rate : {11025, 22050, 44100, 48000}) {
		MxInitialize(rate);
		for (SoundID id : CHOSEN) {
			SndPlayFx(id);
			Output output;
			output.Drain();
			fmt::print(stderr, "SOUND rate {} {} {}\n", rate, id, output.Text());
		}
	}
	MxInitialize(44100);
}

static void Volumes()
{
	for (uint8_t volume : {0, 1, 63, 100, 127}) {
		SetEffectVolume(volume);
		SndPlayFx(40);
		Output output;
		output.Drain();
		fmt::print(stderr, "SOUND volume {} {}\n", volume, output.Text());
	}
}

/** Eight sounds have a channel, the ninth has none; together they pass the highest value. */
static void Many()
{
	for (uint count : {2, 8, 9}) {
		for (uint i = 0; i < count; i++) SndPlayFx(60 + i);
		Output output;
		output.Drain();
		fmt::print(stderr, "SOUND many {} {}\n", count, output.Text());
	}
}

/** A change of the set stops what plays; a sound started before the mixer saw that plays on. */
static void Stops()
{
	for (bool restart : {false, true}) {
		SndPlayFx(LONG);
		SndPlayFx(1);
		Output before;
		for (uint i = 0; i < 2; i++) before.Mix();
		fmt::print(stderr, "SOUND stop before {} {}\n", restart, before.Text());
		UseSet(restart ? "New bank" : "Old bank");
		if (restart) SndPlayFx(1);
		Output after;
		after.Drain();
		fmt::print(stderr, "SOUND stop after {} {}\n", restart, after.Text());
	}
}

static uint _music_position;
static void MusicStream(int16_t *buffer, size_t samples)
{
	for (size_t i = 0; i < 2 * samples; i++) {
		if (buffer[i] != 0) std::abort(); // The buffer is 0-initialized.
		buffer[i] = static_cast<int16_t>((_music_position++ * 97) % 20011 - 10005);
	}
}

/** The music is in the buffer before the sounds, and a new rate ends it. */
static void Music()
{
	_music_position = 0;
	uint32_t rate = MxSetMusicSource(MusicStream);
	SndPlayFx(LONG);
	Output with;
	for (uint i = 0; i < 4; i++) with.Mix(700 + i);
	fmt::print(stderr, "SOUND music {} with {}\n", rate, with.Text());
	MxInitialize(rate);
	Output without;
	without.Drain();
	fmt::print(stderr, "SOUND music {} without {}\n", rate, without.Text());
	MxSetMusicSource(MusicStream);
	MxSetMusicSource(nullptr);
	fmt::print(stderr, "SOUND music {} removed {}\n", rate, Output{}.Mix());
}

/** Where a tile's sound is heard: its box in and beside the view, at the edges of the map and at each zoom level. */
static void Places()
{
	Viewport &vp = *GetMainWindow()->viewport;
	const Viewport saved = vp;
	const uint x = Map::MaxX(), y = Map::MaxY();
	const TileIndex tiles[] = {TileXY(20, 30), TileXY(0, 0), TileXY(x, 0), TileXY(0, y), TileXY(x, y), TileXY(x - 1, y - 1), TileXY(1, 1)};
	for (ZoomLevel zoom = ZoomLevel::Begin; zoom != ZoomLevel::End; zoom++) {
		vp.zoom = zoom;
		vp.virtual_width = ScaleByZoom(vp.width, zoom);
		vp.virtual_height = ScaleByZoom(vp.height, zoom);
		for (TileIndex tile : tiles) {
			Point centre = RemapCoords(std::min(x - 1, TileX(tile)) * TILE_SIZE + TILE_SIZE / 2, std::min(y - 1, TileY(tile)) * TILE_SIZE + TILE_SIZE / 2, 0);
			/* The view's left edge from the sound's centre: far right, just right (a pan below 0), left, middle, just left (a pan above 1) and far left. */
			const int width = vp.virtual_width;
			for (int offset : {400, 100, 1, -width / 4, -width / 2, -width + 1, -width - 100, -width - 400}) {
				vp.virtual_left = centre.x + offset;
				vp.virtual_top = centre.y - vp.virtual_height / 2;
				SndPlayTileFx(40, tile);
				Output output;
				output.Drain();
				fmt::print(stderr, "SOUND place {} {} {} {}\n", to_underlying(zoom), tile.base(), offset, output.Text());
			}
			vp.virtual_left = centre.x - width / 2;
			for (int offset : {200, -vp.virtual_height - 200}) {
				vp.virtual_top = centre.y + offset;
				SndPlayTileFx(40, tile);
				Output output;
				output.Drain();
				fmt::print(stderr, "SOUND place {} {} above {} {}\n", to_underlying(zoom), tile.base(), offset, output.Text());
			}
		}
	}
	vp = saved;
}

extern Company *DoStartupNewCompany(bool, CompanyID);

/** The sound of each command that builds rails, roads, airports or waterways, which its callback plays: not if it is off, nor for a command that fails. */
static void Construction()
{
	Viewport &vp = *GetMainWindow()->viewport;
	const Viewport saved = vp;
	const bool confirm = _settings_client.sound.confirm;
	/* The commands need a company, and the game starts without one. */
	const Company *company = DoStartupNewCompany(false, CompanyID::Invalid());
	if (company == nullptr) std::abort();
	AutoRestoreBackup<CompanyID> local(_local_company, company->index);
	AutoRestoreBackup<CompanyID> current(_current_company, company->index);
	/* A flat field of 7 by 3 tiles for the rails and one for the roads, and of 5 by 3 for a canal and an airport, with each of the two settings. */
	auto place = [](uint width) {
		auto free = [](TileIndex t) { return IsTileType(t, MP_CLEAR) && GetTileSlope(t) == SLOPE_FLAT; };
		for (uint next = 0; next < Map::Size(); next++) {
			const TileIndex corner{next};
			if (TileX(corner) < 2 || TileY(corner) < 2 || TileX(corner) + 8 > Map::MaxX() || TileY(corner) + 4 > Map::MaxY()) continue;
			bool all = true;
			for (uint x = 0; x < width; x++) {
				for (uint y = 0; y < 3; y++) all &= free(TileAddXY(corner, x, y));
			}
			if (all) return corner;
		}
		return INVALID_TILE;
	};
	for (bool on : {true, false}) {
		_settings_client.sound.confirm = on;
		auto play = [on](std::string_view name, bool done) {
			Output output;
			output.Drain();
			fmt::print(stderr, "SOUND build {} {} {} {}\n", name, on ? "on" : "off", done ? "built" : "failed", output.Text());
		};
		auto look_at = [&vp](TileIndex tile) {
			const Point centre = RemapCoords(TileX(tile) * TILE_SIZE, TileY(tile) * TILE_SIZE, 0);
			vp.virtual_left = centre.x - vp.virtual_width / 2;
			vp.virtual_top = centre.y - vp.virtual_height / 2;
		};
		for (bool road : {false, true}) {
			const TileIndex base = place(7);
			if (base == INVALID_TILE) break;
			const TileIndex tile = TileAddXY(base, 1, 1);
			look_at(tile);
			const TileIndex slope = TileAddXY(tile, 3, 0);
			Command<CMD_TERRAFORM_LAND>::Post(STR_NULL, slope, SLOPE_SW, true);
			play("nothing", GetTileSlope(slope) == SLOPE_SW);
			/* The second round is refused, as the first has built there: a depot or a station only on the tunnel, not on its like. */
			for (bool again : {false, true}) {
				const TileIndex depot = again ? slope : TileAddXY(tile, 1, 0);
				const TileIndex station = again ? slope : TileAddXY(tile, 2, 0);
				if (road) {
					play("road", Command<CMD_BUILD_ROAD>::Post(STR_NULL, CcPlaySound_CONSTRUCTION_OTHER, tile, ROAD_X, ROADTYPE_ROAD, DRD_NONE, TownID::Invalid()));
					play("road-depot", Command<CMD_BUILD_ROAD_DEPOT>::Post(STR_NULL, CcRoadDepot, depot, ROADTYPE_ROAD, DIAGDIR_NW));
					play("road-stop", Command<CMD_BUILD_ROAD_STOP>::Post(STR_NULL, CcRoadStop, station, 1, 1, RoadStopType::Bus, false, DIAGDIR_NW, ROADTYPE_ROAD, ROADSTOP_CLASS_DFLT, 0, NEW_STATION, false));
					play("road-tunnel", Command<CMD_BUILD_TUNNEL>::Post(STR_NULL, CcBuildRoadTunnel, slope, TRANSPORT_ROAD, ROADTYPE_ROAD));
				} else {
					play("rail", Command<CMD_BUILD_SINGLE_RAIL>::Post(STR_NULL, CcPlaySound_CONSTRUCTION_RAIL, tile, RAILTYPE_RAIL, TRACK_X, false));
					play("depot", Command<CMD_BUILD_TRAIN_DEPOT>::Post(STR_NULL, CcRailDepot, depot, RAILTYPE_RAIL, DIAGDIR_NW));
					play("station", Command<CMD_BUILD_RAIL_STATION>::Post(STR_NULL, CcStation, station, RAILTYPE_RAIL, AXIS_X, 1, 1, STAT_CLASS_DFLT, 0, NEW_STATION, false));
					play("tunnel", Command<CMD_BUILD_TUNNEL>::Post(STR_NULL, CcBuildRailTunnel, slope, TRANSPORT_RAIL, RAILTYPE_RAIL));
				}
			}
		}
		const TileIndex canal = place(5);
		if (canal == INVALID_TILE) break;
		const TileIndex airport = TileAddXY(canal, 1, 0);
		look_at(airport);
		/* The second round is refused: each is there already, and a buoy needs water. */
		for (bool again : {false, true}) {
			play("canal", Command<CMD_BUILD_CANAL>::Post(STR_NULL, CcPlaySound_CONSTRUCTION_WATER, canal, canal, WaterClass::Canal, false));
			play("buoy", Command<CMD_BUILD_BUOY>::Post(STR_NULL, CcBuildDocks, again ? airport : canal));
			play("airport", Command<CMD_BUILD_AIRPORT>::Post(STR_NULL, CcBuildAirport, airport, AT_SMALL, 0, NEW_STATION, false));
		}
	}
	_settings_client.sound.confirm = confirm;
	vp = saved;
}

/** Each song of the two music sets as the reader gives it, and written by `dumpsmf`, which exists since the first MidiFile. */
static void Midi()
{
	IConsoleCmdExec("dumpsmf early.mid");
	uint index = 0;
	for (const char *set : {"MIDI songs", "MIDI refusals"}) {
		BaseMusic::SetSetByName(set);
		for (const MusicSongInfo &song : BaseMusic::GetUsedSet()->songinfo) {
			if (song.songname.empty()) continue;
			MidiFile file;
			bool loaded = file.LoadSong(song);
			fmt::print(stderr, "SOUND midi {} {} {}\n", index, loaded, file.tickdiv);
			for (const auto &tempo : file.tempos) fmt::print(stderr, "SOUND midi tempo {} {}\n", tempo.ticktime, tempo.tempo);
			for (const auto &block : file.blocks) fmt::print(stderr, "SOUND midi block {} {} {}\n", block.ticktime, block.realtime, FormatArrayAsHex(block.data));
			if (loaded) IConsoleCmdExec(fmt::format("dumpsmf {}.mid", index));
			index++;
		}
	}
	for (std::string_view command : {"dumpsmf", "dumpsmf late.mid", "dumpsmf two names.mid", "help dumpsmf"}) IConsoleCmdExec(command);
}

static bool SoundScenario(std::span<std::string_view> args)
{
	if (args.size() != 1) return false;
	MxInitialize(44100);
	SetEffectVolume(127);
	fmt::print(stderr, "SOUND count {}\n", GetNumSounds());
	/* The NewGRFs' own sounds first, while the originals they replaced are not loaded. */
	for (uint id = ORIGINAL_SAMPLE_COUNT; id < GetNumSounds(); id++) Entry("newgrf", id);
	for (std::string_view set : {"New bank", "Old bank", "Wrong count", "NoSound"}) {
		UseSet(set);
		/* A sound that failed to load is not tried again, and one that is loaded is not loaded again. */
		for (uint round = 0; round < 2; round++) {
			for (SoundID id = 0; id < ORIGINAL_SAMPLE_COUNT; id++) Entry(set, id);
		}
	}
	UseSet("New bank");
	Rates();
	Volumes();
	Many();
	Stops();
	Music();
	Places();
	Construction();
	/* The sounds that the NewGRFs replaced stay through every change of the set. */
	for (SoundID id : {51, 52, 53}) {
		SndPlayFx(id);
		Output output;
		output.Drain();
		fmt::print(stderr, "SOUND override {} {} {}\n", id, GetSound(id)->grf_container_ver, output.Text());
	}
	Midi();
	fmt::print(stderr, "SOUND complete\n");
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("sound_scenario", SoundScenario);
}
