/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file sound-console.cpp The sounds of base sets and NewGRFs, and the mixer's output. */
#include "stdafx.h"
#include "console_func.h"
#include "console_internal.h"
#include "base_media_music.h"
#include "base_media_sounds.h"
#include "core/format.hpp"
#include "landscape.h"
#include "map_func.h"
#include "mixer.h"
#include "music/midifile.hpp"
#include "sound_func.h"
#include "string_func.h"
#include "viewport_func.h"
#include "viewport_type.h"
#include "window_func.h"
#include "window_gui.h"
#include "zoom_func.h"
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
