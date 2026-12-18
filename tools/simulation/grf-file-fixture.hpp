/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * A GRFFile a fixture builds, in both roles. The original's GRFFile is a C++ struct with
 * default member values; the candidate's is a Rust record (newgrf.rs) with none, whose
 * vectors Rust frees. FixtureGRFFile starts zeroed and frees its specs and vectors in the
 * candidate, FixtureAssign copies a list into a member by its elements, and FixtureGetParam
 * is GRFFile::GetParam's bounds-checked read.
 */
#ifndef GRF_FILE_FIXTURE_HPP
#define GRF_FILE_FIXTURE_HPP
#include "newgrf.h"
#ifdef WITH_RUST
#include "rust/services_ffi.h"
extern "C" {
void openttd_test_grf_file_drop(const OpenTTDSharedServices *, GRFFile *);
void openttd_test_u32_vector_assign(RustVector<uint32_t> *, const uint32_t *, size_t);
}
/** The candidate's record, zeroed, which deletes its specs and frees its vectors. */
struct FixtureGRFFile : GRFFile {
	FixtureGRFFile() : GRFFile{} {}
	FixtureGRFFile(const FixtureGRFFile &) = delete;
	FixtureGRFFile &operator=(const FixtureGRFFile &) = delete;
	~FixtureGRFFile() { openttd_test_grf_file_drop(&GetRustSharedServices(), this); }
};
/** Assign `values` to a vector member of 32-bit elements, element by element. */
template <typename T, typename R>
inline void FixtureAssign(RustVector<T> &member, const R &values)
{
	static_assert(sizeof(T) == sizeof(uint32_t));
	std::vector<T> copy(std::begin(values), std::end(values));
	openttd_test_u32_vector_assign(reinterpret_cast<RustVector<uint32_t> *>(&member), reinterpret_cast<const uint32_t *>(copy.data()), copy.size());
}
template <typename T>
inline void FixtureAssign(RustVector<T> &member, std::initializer_list<T> values) { FixtureAssign(member, std::vector<T>(values)); }
/** GetFileByGRFID: the loaded file with `grfid`, or nullptr. */
inline GRFFile *GetFileByGRFID(uint32_t grfid)
{
	for (const GRFFile &file : GetAllGRFFiles()) {
		if (file.grfid == grfid) return const_cast<GRFFile *>(&file);
	}
	return nullptr;
}
#else
using FixtureGRFFile = GRFFile;
template <typename V, typename R>
inline void FixtureAssign(V &member, const R &values) { member.assign(std::begin(values), std::end(values)); }
template <typename V, typename T>
inline void FixtureAssign(V &member, std::initializer_list<T> values) { member.assign(values.begin(), values.end()); }
#endif
/** GRFFile::GetParam: parameter `number` of the file, or 0 past its parameters. */
inline uint32_t FixtureGetParam(const GRFFile &file, uint number) { return number < std::size(file.param) ? file.param[number] : 0; }
#endif /* GRF_FILE_FIXTURE_HPP */
