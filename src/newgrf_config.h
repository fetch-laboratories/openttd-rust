/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_config.h Functions to find and configure NewGRFs. */

#ifndef NEWGRF_CONFIG_H
#define NEWGRF_CONFIG_H

#include "strings_type.h"
#include "fileio_type.h"
#include "textfile_type.h"
#include "newgrf_text.h"
#include "3rdparty/md5/md5.h"

/** GRF config bit flags */
enum GRFConfigFlag : uint8_t {
	System,     ///< GRF file is an openttd-internal system grf
	Unsafe,     ///< GRF file is unsafe for static usage
	Static,     ///< GRF file is used statically (can be used in any MP game)
	Compatible, ///< GRF file does not exactly match the requested GRF (different MD5SUM), but grfid matches)
	Copy,       ///< The data is copied from a grf in _all_grfs
	InitOnly,   ///< GRF file is processed up to GLS_INIT
	Reserved,   ///< GRF file passed GLS_RESERVE stage
	Invalid,    ///< GRF is unusable with this version of OpenTTD
};
using GRFConfigFlags = EnumBitSet<GRFConfigFlag, uint8_t>;

/** Status of GRF */
enum GRFStatus : uint8_t {
	GCS_UNKNOWN,      ///< The status of this grf file is unknown
	GCS_DISABLED,     ///< GRF file is disabled
	GCS_NOT_FOUND,    ///< GRF file was not found in the local cache
	GCS_INITIALISED,  ///< GRF file has been initialised
	GCS_ACTIVATED,    ///< GRF file has been activated
};

/** Encountered GRF bugs */
enum class GRFBug : uint8_t {
	VehLength       = 0, ///< Length of rail vehicle changes when not inside a depot
	VehRefit        = 1, ///< Articulated vehicles carry different cargoes resp. are differently refittable than specified in purchase list
	VehPoweredWagon = 2, ///< Powered wagon changed poweredness state when not inside a depot
	UnknownCbResult = 3, ///< A callback returned an unknown/invalid result
	VehCapacity     = 4, ///< Capacity of vehicle changes when not refitting or arranging
};
using GRFBugs = EnumBitSet<GRFBug, uint8_t>;

/** Status of post-gameload GRF compatibility check */
enum GRFListCompatibility : uint8_t {
	GLC_ALL_GOOD,   ///< All GRF needed by game are present
	GLC_COMPATIBLE, ///< Compatible (eg. the same ID, but different checksum) GRF found in at least one case
	GLC_NOT_FOUND,  ///< At least one GRF couldn't be found (higher priority than GLC_COMPATIBLE)
};

/** Information that can/has to be stored about a GRF's palette. */
enum GRFPalette : uint8_t {
	GRFP_USE_BIT     = 0,   ///< The bit used for storing the palette to use.
	GRFP_GRF_OFFSET  = 2,   ///< The offset of the GRFP_GRF data.
	GRFP_GRF_SIZE    = 2,   ///< The size of the GRFP_GRF data.
	GRFP_BLT_OFFSET  = 4,   ///< The offset of the GRFP_BLT data.
	GRFP_BLT_SIZE    = 1,   ///< The size of the GRFP_BLT data.

	GRFP_USE_DOS     = 0x0, ///< The palette state is set to use the DOS palette.
	GRFP_USE_WINDOWS = 0x1, ///< The palette state is set to use the Windows palette.
	GRFP_USE_MASK    = 0x1, ///< Bitmask to get only the use palette use states.

	GRFP_GRF_UNSET   = 0x0 << GRFP_GRF_OFFSET,          ///< The NewGRF provided no information.
	GRFP_GRF_DOS     = 0x1 << GRFP_GRF_OFFSET,          ///< The NewGRF says the DOS palette can be used.
	GRFP_GRF_WINDOWS = 0x2 << GRFP_GRF_OFFSET,          ///< The NewGRF says the Windows palette can be used.
	GRFP_GRF_ANY     = GRFP_GRF_DOS | GRFP_GRF_WINDOWS, ///< The NewGRF says any palette can be used.
	GRFP_GRF_MASK    = GRFP_GRF_ANY,                    ///< Bitmask to get only the NewGRF supplied information.

	GRFP_BLT_UNSET   = 0x0 << GRFP_BLT_OFFSET,          ///< The NewGRF provided no information or doesn't care about a 32 bpp blitter.
	GRFP_BLT_32BPP   = 0x1 << GRFP_BLT_OFFSET,          ///< The NewGRF prefers a 32 bpp blitter.
	GRFP_BLT_MASK    = GRFP_BLT_32BPP,                  ///< Bitmask to only get the blitter information.
};


/** The possible types of a newgrf parameter. */
enum GRFParameterType : uint8_t {
	PTYPE_UINT_ENUM, ///< The parameter allows a range of numbers, each of which can have a special name
	PTYPE_BOOL,      ///< The parameter is either 0 or 1
	PTYPE_END,       ///< Invalid parameter type
};

/** Method to find GRFs using FindGRFConfig */
enum FindGRFConfigMode : uint8_t {
	FGCM_EXACT,       ///< Only find Grfs matching md5sum
	FGCM_COMPATIBLE,  ///< Find best compatible Grf wrt. desired_version
	FGCM_NEWEST,      ///< Find newest Grf
	FGCM_NEWEST_VALID,///< Find newest Grf, ignoring Grfs with GRFConfigFlag::Invalid set
	FGCM_ANY,         ///< Use first found
};

extern "C" {
extern const uint _missing_extra_graphics; ///< Number of sprites provided by the fallback extra GRF, i.e. missing in the baseset.
extern int _skip_all_newgrf_scanning;      ///< Set this flag to prevent any NewGRF scanning from being done, 1 for the next scan alone.
}

/** GRFConfig::MAX_NUM_PARAMS: the number of parameters of a GRF. */
static constexpr uint8_t GRF_CONFIG_MAX_NUM_PARAMS = 0x80;

/* GRFIdentifier, GRFError, GRFParameterInfo with its value names, and GRFConfig are defined in Rust (newgrf_config.rs). */
#include "rust/rust_vector.h"
#include "rust/owned_bytes.h"
#include "rust/string_services.h"
#include "abi-record-newgrf_config.h"

/** A list of owned configs, a std::vector<std::unique_ptr<GRFConfig>> in the original. */
using GRFConfigList = RustVector<GRFConfig *>;

extern "C" {
GRFConfig *openttd_rust_grf_config_new(OpenTTDByteSpan filename);
GRFConfig *openttd_rust_grf_config_clone(const GRFConfig *config);
void openttd_rust_grf_config_delete(GRFConfig *config);
OpenTTDByteSpan openttd_rust_grf_config_name(const GRFConfig *config);
void openttd_rust_grf_config_set_params(GRFConfig *config, const uint32_t *pars, size_t count);
void openttd_rust_grf_config_copy_params(GRFConfig *config, const GRFConfig *src);
uint8_t openttd_rust_grf_config_is_compatible(const GRFConfig *config, uint32_t old_version);
uint32_t openttd_rust_grf_config_get_value(const GRFConfig *config, const GRFParameterInfo *info);
void openttd_rust_grf_config_set_value(GRFConfig *config, const GRFParameterInfo *info, uint32_t value);
void openttd_rust_grf_config_set_parameter_defaults(GRFConfig *config);
void openttd_rust_grf_config_param_push_zero(GRFConfig *config);
void openttd_rust_grf_config_param_pop(GRFConfig *config);
void openttd_rust_grf_parameter_info_init(GRFParameterInfo *info, uint8_t nr);
GRFConfigList *openttd_rust_all_grfs();
GRFConfigList *openttd_rust_grfconfig();
GRFConfigList *openttd_rust_grfconfig_newgame();
GRFConfigList *openttd_rust_grfconfig_static();
void openttd_rust_grf_config_list_insert(GRFConfigList *list, size_t position, GRFConfig *config);
void openttd_rust_grf_config_list_replace(GRFConfigList *list, size_t position, GRFConfig *config);
void openttd_rust_grf_config_list_erase(GRFConfigList *list, size_t first, size_t last);
void openttd_rust_grf_config_list_clear(GRFConfigList *list);
void openttd_rust_grf_config_list_move(GRFConfigList *dst, GRFConfigList *src);
void openttd_rust_grf_config_list_free(GRFConfigList *list);
void openttd_rust_grf_config_list_copy(GRFConfigList *dst, const GRFConfigList *src, bool init_only);
void openttd_rust_grf_config_list_append_static(GRFConfigList *dst);
void openttd_rust_reset_grf_config(bool defaults);
void openttd_rust_grf_build_param_list(const GRFConfig &c, void (*sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
GRFListCompatibility openttd_rust_is_good_grf_config_list(GRFConfigList *grfconfig);
const GRFConfig *openttd_rust_find_grf_config(uint32_t grfid, FindGRFConfigMode mode, const MD5Hash *md5sum, uint32_t desired_version);
GRFConfig *openttd_rust_get_grf_config(uint32_t grfid, uint32_t mask);
}

/** Frees a config Rust made, as the original's std::unique_ptr<GRFConfig> deletes it. */
struct GRFConfigDeleter {
	void operator()(GRFConfig *config) const noexcept { openttd_rust_grf_config_delete(config); }
};
/** An owned config. */
using GRFConfigPtr = std::unique_ptr<GRFConfig, GRFConfigDeleter>;

/** std::make_unique<GRFConfig>(). */
inline GRFConfigPtr MakeGRFConfig() { return GRFConfigPtr(openttd_rust_grf_config_new({})); }
/** std::make_unique<GRFConfig>(filename). */
inline GRFConfigPtr MakeGRFConfig(std::string_view filename) { return GRFConfigPtr(openttd_rust_grf_config_new({reinterpret_cast<const uint8_t *>(filename.data()), filename.size()})); }
/** std::make_unique<GRFConfig>(config): the copy constructor. */
inline GRFConfigPtr MakeGRFConfig(const GRFConfig &config) { return GRFConfigPtr(openttd_rust_grf_config_clone(&config)); }

/**
 * Does the identification match the provided values?
 * @param ident  The identification.
 * @param grfid  Expected grfid.
 * @param md5sum Expected md5sum, may be \c nullptr (in which case, do not check it).
 * @return the object has the provided grfid and md5sum.
 */
inline bool HasGrfIdentifier(const GRFIdentifier &ident, uint32_t grfid, const MD5Hash *md5sum)
{
	if (ident.grfid != grfid) return false;
	if (md5sum == nullptr) return true;
	return *md5sum == ident.md5sum;
}

/** GRFConfig::GetName: the name of this grf, or its filename when the name isn't known. */
inline std::string GetName(const GRFConfig &config)
{
	OpenTTDByteSpan name = openttd_rust_grf_config_name(&config);
	return name.size == 0 ? std::string{} : std::string(reinterpret_cast<const char *>(name.data), name.size);
}
/** GRFConfig::GetDescription: the grf info, if any. */
inline std::optional<std::string> GetDescription(const GRFConfig &config)
{
	auto str = GetGRFStringFromGRFText(config.info);
	if (!str.has_value()) return std::nullopt;
	return std::string(*str);
}
/** GRFConfig::GetURL: the grf url, if any. */
inline std::optional<std::string> GetURL(const GRFConfig &config)
{
	auto str = GetGRFStringFromGRFText(config.url);
	if (!str.has_value()) return std::nullopt;
	return std::string(*str);
}
/** GRFConfig::IsCompatible: whether this NewGRF can replace an older version of the same NewGRF. */
inline bool IsCompatible(const GRFConfig &config, uint32_t old_version) { return openttd_rust_grf_config_is_compatible(&config, old_version) != 0; }
/** GRFConfig::SetParams. */
inline void SetParams(GRFConfig &config, std::span<const uint32_t> pars) { openttd_rust_grf_config_set_params(&config, pars.data(), pars.size()); }
/** GRFConfig::CopyParams: copy the parameter information from the \a src config. */
inline void CopyParams(GRFConfig &config, const GRFConfig &src) { openttd_rust_grf_config_copy_params(&config, &src); }
/** GRFConfig::GetValue: the value of the given user-changeable parameter. */
inline uint32_t GetValue(const GRFConfig &config, const GRFParameterInfo &info) { return openttd_rust_grf_config_get_value(&config, &info); }
/** GRFConfig::SetValue: set the value of the given user-changeable parameter. */
inline void SetValue(GRFConfig &config, const GRFParameterInfo &info, uint32_t value) { openttd_rust_grf_config_set_value(&config, &info, value); }
/** GRFConfig::SetParameterDefaults: set the default value for all parameters as specified by action14. */
inline void SetParameterDefaults(GRFConfig &config) { openttd_rust_grf_config_set_parameter_defaults(&config); }
/** GRFConfig::param.emplace_back(0). */
inline void AddGRFParam(GRFConfig &config) { openttd_rust_grf_config_param_push_zero(&config); }
/** GRFConfig::param.pop_back(). */
inline void RemoveLastGRFParam(GRFConfig &config) { openttd_rust_grf_config_param_pop(&config); }
std::optional<std::string> GetTextfile(const GRFConfig &config, TextfileType type);

/** A GRFConfigList C++ owns, which frees its configs when it is destroyed. */
class OwnedGRFConfigList : public GRFConfigList {
public:
	OwnedGRFConfigList() : GRFConfigList{nullptr, 0, 0} {}
	OwnedGRFConfigList(const OwnedGRFConfigList &) = delete;
	OwnedGRFConfigList &operator=(const OwnedGRFConfigList &) = delete;
	OwnedGRFConfigList(OwnedGRFConfigList &&other) noexcept : GRFConfigList{other.items, other.count, other.capacity}
	{
		other.items = nullptr;
		other.count = 0;
		other.capacity = 0;
	}
	OwnedGRFConfigList &operator=(OwnedGRFConfigList &&other) noexcept
	{
		openttd_rust_grf_config_list_move(this, &other);
		return *this;
	}
	~OwnedGRFConfigList() { openttd_rust_grf_config_list_free(this); }
};

inline GRFConfigList &_all_grfs = *openttd_rust_all_grfs();                   ///< First item in list of all scanned NewGRFs
inline GRFConfigList &_grfconfig = *openttd_rust_grfconfig();                 ///< First item in list of current GRF set up
inline GRFConfigList &_grfconfig_newgame = *openttd_rust_grfconfig_newgame(); ///< First item in list of default GRF set up
inline GRFConfigList &_grfconfig_static = *openttd_rust_grfconfig_static();   ///< First item in list of static GRF set up

/** list.insert(list.begin() + position, std::move(config)). */
inline void InsertGRFConfig(GRFConfigList &list, size_t position, GRFConfigPtr &&config) { openttd_rust_grf_config_list_insert(&list, position, config.release()); }
/** list[position] = std::move(config): the displaced config is freed. */
inline void ReplaceGRFConfig(GRFConfigList &list, size_t position, GRFConfigPtr &&config) { openttd_rust_grf_config_list_replace(&list, position, config.release()); }
/** list.erase(list.begin() + first, list.begin() + last): the erased configs are freed. */
inline void EraseGRFConfigs(GRFConfigList &list, size_t first, size_t last) { openttd_rust_grf_config_list_erase(&list, first, last); }
/** Clear a GRF Config list, freeing all nodes. */
inline void ClearGRFConfigList(GRFConfigList &config) { openttd_rust_grf_config_list_clear(&config); }
/** dst = std::move(src). */
inline void MoveGRFConfigList(GRFConfigList &dst, GRFConfigList &src) { openttd_rust_grf_config_list_move(&dst, &src); }
/** Copy a GRF Config list. */
inline void CopyGRFConfigList(GRFConfigList &dst, const GRFConfigList &src, bool init_only) { openttd_rust_grf_config_list_copy(&dst, &src, init_only); }
/** Appends the static GRFs to a list of GRFs. */
inline void AppendStaticGRFConfigs(GRFConfigList &dst) { openttd_rust_grf_config_list_append_static(&dst); }
/** Reset the current GRF Config to either blank or newgame settings. */
inline void ResetGRFConfig(bool defaults) { openttd_rust_reset_grf_config(defaults); }
/** Check if all GRFs in the GRF config from a savegame can be loaded. */
inline GRFListCompatibility IsGoodGRFConfigList(GRFConfigList &grfconfig) { return openttd_rust_is_good_grf_config_list(&grfconfig); }
/** Find a NewGRF in the scanned list. */
inline const GRFConfig *FindGRFConfig(uint32_t grfid, FindGRFConfigMode mode, const MD5Hash *md5sum = nullptr, uint32_t desired_version = 0) { return openttd_rust_find_grf_config(grfid, mode, md5sum, desired_version); }
/** Retrieve a NewGRF from the current config by its grfid. */
inline GRFConfig *GetGRFConfig(uint32_t grfid, uint32_t mask = 0xFFFFFFFF) { return openttd_rust_get_grf_config(grfid, mask); }

/** Callback for NewGRF scanning. */
struct NewGRFScanCallback {
	/** Make sure the right destructor gets called. */
	virtual ~NewGRFScanCallback() = default;
	/** Called whenever the NewGRF scan completed. */
	virtual void OnNewGRFsScanned() = 0;
};

bool FillGRFDetails(GRFConfig &config, bool is_static, Subdirectory subdir = NEWGRF_DIR);
/** Build a string containing space separated parameter values. */
inline std::string GRFBuildParamList(const GRFConfig &c)
{
	std::string result;
	openttd_rust_grf_build_param_list(c, RustStringAppend, &result);
	return result;
}

/* In newgrf_gui.cpp */
void ShowNewGRFSettings(bool editable, bool show_params, bool exec_changes, GRFConfigList &config);
void OpenGRFParameterWindow(bool is_baseset, GRFConfig &c, bool editable);

void UpdateNewGRFScanStatus(uint num, std::string &&name);
void UpdateNewGRFConfigPalette(int32_t new_value = 0);

#endif /* NEWGRF_CONFIG_H */
