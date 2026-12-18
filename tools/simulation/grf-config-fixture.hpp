/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * A GRFConfig a fixture builds or reads, in both roles. The original's GRFConfig is a C++ struct
 * held by std::unique_ptr in std::vector lists, with std::string members and member functions;
 * the candidate's is a Rust record (newgrf_config.rs) that Rust allocates, held in RustVector
 * lists of owned pointers, with byte-vector members and free functions. What differs between
 * the roles is written here once.
 */
#ifndef GRF_CONFIG_FIXTURE_HPP
#define GRF_CONFIG_FIXTURE_HPP
#include "newgrf_config.h"
#include <memory>
#include <optional>
#include <string_view>
#ifdef WITH_RUST
extern "C" const GRFTextList *openttd_test_grf_text_wrapper_list(const GRFTextWrapper *text);
/** An owned config. */
using FixtureGRFConfigPtr = GRFConfigPtr;
/** `std::make_unique<GRFConfig>(filename)`. */
inline FixtureGRFConfigPtr FixtureMakeGRFConfig(std::string_view filename) { return MakeGRFConfig(filename); }
/** `std::make_unique<GRFConfig>(config)`, the copy constructor. */
inline FixtureGRFConfigPtr FixtureCopyGRFConfig(const GRFConfig &config) { return MakeGRFConfig(config); }
/** `list.push_back(std::move(config))`. */
inline void FixtureAppend(GRFConfigList &list, FixtureGRFConfigPtr &&config) { InsertGRFConfig(list, list.size(), std::move(config)); }
/** `list.pop_back()`. */
inline void FixturePopBack(GRFConfigList &list) { EraseGRFConfigs(list, list.size() - 1, list.size()); }
/** `list.back().get()`. */
inline GRFConfig *FixtureBack(GRFConfigList &list) { return list.back(); }
/** `config.GetName()`. */
inline std::string FixtureName(const GRFConfig &config) { return GetName(config); }
/** A string member's bytes. */
inline std::string_view FixtureView(const RustVector<uint8_t> &member) { return RustBytesView(member); }
/** `config.SetParameterDefaults()`. */
inline void FixtureSetParameterDefaults(GRFConfig &config) { SetParameterDefaults(config); }
/** `config.GetDescription()`. */
inline std::optional<std::string> FixtureDescription(const GRFConfig &config) { return GetDescription(config); }
/** `config.GetURL()`. */
inline std::optional<std::string> FixtureURL(const GRFConfig &config) { return GetURL(config); }
/** The list a text wrapper holds, or nullptr without one. */
inline const GRFTextList *FixtureTextList(const GRFTextWrapper &text) { return openttd_test_grf_text_wrapper_list(&text); }
/** `config.param_info[index]`, or nullptr when that element holds no info. */
inline const GRFParameterInfo *FixtureParamInfo(const GRFConfig &config, size_t index) { return config.param_info[index].has_value ? &config.param_info[index].value : nullptr; }
/** `std::erase_if(list, predicate)`: the configs the predicate takes are freed, the others keep their order. */
template <typename Predicate>
inline void FixtureEraseGRFConfigs(GRFConfigList &list, Predicate predicate)
{
	for (size_t i = list.size(); i > 0; i--) {
		if (predicate(list[i - 1])) EraseGRFConfigs(list, i - 1, i);
	}
}
#else
using FixtureGRFConfigPtr = std::unique_ptr<GRFConfig>;
inline FixtureGRFConfigPtr FixtureMakeGRFConfig(std::string_view filename) { return std::make_unique<GRFConfig>(std::string(filename)); }
inline FixtureGRFConfigPtr FixtureCopyGRFConfig(const GRFConfig &config) { return std::make_unique<GRFConfig>(config); }
inline void FixtureAppend(GRFConfigList &list, FixtureGRFConfigPtr &&config) { list.push_back(std::move(config)); }
inline void FixturePopBack(GRFConfigList &list) { list.pop_back(); }
inline GRFConfig *FixtureBack(GRFConfigList &list) { return list.back().get(); }
inline std::string FixtureName(const GRFConfig &config) { return config.GetName(); }
inline std::string_view FixtureView(const std::string &member) { return member; }
inline void FixtureSetParameterDefaults(GRFConfig &config) { config.SetParameterDefaults(); }
inline std::optional<std::string> FixtureDescription(const GRFConfig &config) { return config.GetDescription(); }
inline std::optional<std::string> FixtureURL(const GRFConfig &config) { return config.GetURL(); }
inline const GRFTextList *FixtureTextList(const GRFTextWrapper &text) { return text.get(); }
inline const GRFParameterInfo *FixtureParamInfo(const GRFConfig &config, size_t index) { return config.param_info[index].has_value() ? &*config.param_info[index] : nullptr; }
template <typename Predicate>
inline void FixtureEraseGRFConfigs(GRFConfigList &list, Predicate predicate) { std::erase_if(list, [&predicate](const auto &config) { return predicate(config.get()); }); }
#endif
#endif /* GRF_CONFIG_FIXTURE_HPP */
