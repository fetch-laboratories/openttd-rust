/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file pool.hpp Native item/lifetime operations over canonical Rust pool policy. */
#ifndef RUST_POOL_HPP
#define RUST_POOL_HPP
#include "pool_ffi.h"
#include "../core/pool_type.hpp"
#include "../error_func.h"
#include "../saveload/saveload_error.hpp"

/** PoolBase keeps registration and cleanup-mask order; all mutable metadata is Rust-owned. */
template <class Titem, typename Tindex, size_t Tgrowth_step, PoolType Tpool_type = PoolType::Normal, bool Tcache = false>
requires std::is_base_of_v<PoolIDBase, Tindex>
struct RustPool : PoolBase {
	static constexpr size_t MAX_SIZE = Tindex::End().base();
	const std::string_view name;
	RustPoolCore *const owner;
	const RustPoolDescriptor *const descriptor;

	explicit RustPool(std::string_view name) : PoolBase(Tpool_type), name(name), owner(this->Create()), descriptor(openttd_rust_pool_descriptor(this->owner)) {}
	~RustPool() override { openttd_rust_pool_drop(this->owner); }
	RustPool(const RustPool &) = delete;
	RustPool &operator=(const RustPool &) = delete;

	template <RustPool *Tpool>
	using PoolItem = PoolItemBase<Titem, Tindex, Tpool>;
	/**
	 * Iterator to iterate all valid T of a pool
	 * @tparam T Type of the class/struct that is going to be iterated
	 */
	template <class T>
	struct PoolIterator {
		typedef T value_type;
		typedef T *pointer;
		typedef T &reference;
		typedef size_t difference_type;
		typedef std::forward_iterator_tag iterator_category;

		explicit PoolIterator(size_t index) : index(index)
		{
			this->ValidateIndex();
		}

		bool operator==(const PoolIterator &other) const { return this->index == other.index; }
		T * operator*() const { return T::Get(this->index); }
		PoolIterator & operator++() { this->index++; this->ValidateIndex(); return *this; }

	private:
		size_t index;
		void ValidateIndex()
		{
			while (this->index < T::GetPoolSize() && !(T::IsValidID(this->index))) this->index++;
			if (this->index >= T::GetPoolSize()) this->index = T::Pool::MAX_SIZE;
		}
	};

	/**
	 * Iterable ensemble of all valid T
	 * @tparam T Type of the class/struct that is going to be iterated
	 */
	template <class T>
	struct IterateWrapper {
		size_t from;
		IterateWrapper(size_t from = 0) : from(from) {}
		PoolIterator<T> begin() { return PoolIterator<T>(this->from); }
		PoolIterator<T> end() { return PoolIterator<T>(T::Pool::MAX_SIZE); }
		bool empty() { return this->begin() == this->end(); }
	};

	/**
	 * Iterator to iterate all valid T of a pool
	 * @tparam T Type of the class/struct that is going to be iterated
	 * @tparam F Filter functor taking a pool index
	 */
	template <class T, class F>
	struct PoolIteratorFiltered {
		typedef T value_type;
		typedef T *pointer;
		typedef T &reference;
		typedef size_t difference_type;
		typedef std::forward_iterator_tag iterator_category;

		explicit PoolIteratorFiltered(size_t index, F filter) : index(index), filter(filter)
		{
			this->ValidateIndex();
		}

		bool operator==(const PoolIteratorFiltered &other) const { return this->index == other.index; }
		T * operator*() const { return T::Get(this->index); }
		PoolIteratorFiltered & operator++() { this->index++; this->ValidateIndex(); return *this; }

	private:
		size_t index;
		F filter;
		void ValidateIndex()
		{
			while (this->index < T::GetPoolSize() && !(T::IsValidID(this->index) && this->filter(this->index))) this->index++;
			if (this->index >= T::GetPoolSize()) this->index = T::Pool::MAX_SIZE;
		}
	};

	/**
	 * Iterable ensemble of all valid T
	 * @tparam T Type of the class/struct that is going to be iterated
	 * @tparam F Filter functor taking a pool index
	 */
	template <class T, class F>
	struct IterateWrapperFiltered {
		size_t from;
		F filter;
		IterateWrapperFiltered(size_t from, F filter) : from(from), filter(filter) {}
		PoolIteratorFiltered<T, F> begin() { return PoolIteratorFiltered<T, F>(this->from, this->filter); }
		PoolIteratorFiltered<T, F> end() { return PoolIteratorFiltered<T, F>(T::Pool::MAX_SIZE, this->filter); }
		bool empty() { return this->begin() == this->end(); }
	};

	size_t GetPoolSize() const { return this->descriptor->first_unused; }
	size_t GetNumItems() const { return this->descriptor->items; }
	bool CleaningPool() const { return this->descriptor->cleaning; }
	Titem *Get(size_t index) const
	{
		assert(index < this->GetPoolSize());
		return static_cast<Titem *>(this->descriptor->slots[index].shell);
	}
	bool IsValidID(size_t index) const { return index < this->GetPoolSize() && this->Get(index) != nullptr; }
	bool CanAllocate(size_t count = 1) { return openttd_rust_pool_can_allocate(this->owner, count) != 0; }
	void CleanPool() override { openttd_rust_pool_clean(this->owner); }

	/** Called by the real record owner; an unpooled shell cannot publish a record. */
	void BindRecord(size_t index, Titem *shell, void *record)
	{
		if (index < this->GetPoolSize() && this->Get(index) == shell) openttd_rust_pool_bind_record(this->owner, index, record);
	}
	void RetireRecord(size_t index, Titem *shell, const void *record)
	{
		if (index < this->GetPoolSize() && this->Get(index) == shell && this->descriptor->slots[index].record == record) openttd_rust_pool_retire_record(this->owner, index);
	}
	/** A base constructor can unwind before its record's shell field was initialized. */
	void RetireUnboundRecord(const void *record)
	{
		for (size_t index = 0; index < this->GetPoolSize(); ++index) {
			if (this->descriptor->slots[index].record == record) {
				openttd_rust_pool_retire_record(this->owner, index);
				return;
			}
		}
	}

	void *GetNew(size_t size)
	{
		void *shell = openttd_rust_pool_allocate(this->owner, size);
		if (shell == nullptr) FatalError("{}: no more free items", this->name);
		return shell;
	}
	void *GetNew(size_t size, size_t index)
	{
		void *shell = openttd_rust_pool_allocate_at(this->owner, size, index);
		if (shell == nullptr) {
			if (index >= MAX_SIZE) SlErrorCorruptFmt("{} index {} out of range ({})", this->name, index, MAX_SIZE);
			SlErrorCorruptFmt("{} index {} already in use", this->name, index);
		}
		return shell;
	}
	void FreeItem(size_t size, size_t index) { openttd_rust_pool_free(this->owner, size, index); }

private:
	RustPoolCore *Create()
	{
		const RustPoolConfig config{
			.max_size = MAX_SIZE, .growth_step = Tgrowth_step, .cache = Tcache, .item_size = sizeof(Titem),
#ifdef WITH_ASSERT
			.assertions = true,
#else
			.assertions = false,
#endif
		};
		const RustPoolNativeOps ops{
			.context = this,
			.allocate = [](void *, size_t size) noexcept -> void * { return std::allocator<uint8_t>{}.allocate(size); },
			.deallocate = [](void *, void *shell, size_t size) noexcept { std::allocator<uint8_t>{}.deallocate(static_cast<uint8_t *>(shell), size); },
			.set_index = [](void *, void *shell, size_t index) noexcept { static_cast<Titem *>(shell)->index = Tindex{static_cast<typename Tindex::BaseType>(index)}; },
			.destroy = [](void *, void *shell) noexcept { delete static_cast<Titem *>(shell); },
			.post_destructor = [](void *, size_t index) noexcept { Titem::PostDestructor(index); },
		};
		return openttd_rust_pool_new(&config, &ops);
	}
};

/**
 * Read-only access to a pool whose items are Rust records with no C++ shell (pool.rs, RecordPool).
 * It allocates and frees nothing.
 */
template <class Titem, typename Tindex>
requires std::is_base_of_v<PoolIDBase, Tindex>
struct RustPoolView {
	const RustPoolDescriptor *descriptor;

	explicit RustPoolView(RustPoolCore *owner) : descriptor(openttd_rust_pool_descriptor(owner)) {}

	size_t GetPoolSize() const { return this->descriptor->first_unused; }
	size_t GetNumItems() const { return this->descriptor->items; }
	Titem *Get(size_t index) const
	{
		assert(index < this->GetPoolSize());
		return static_cast<Titem *>(this->descriptor->slots[index].shell);
	}
	bool IsValidID(size_t index) const { return index < this->GetPoolSize() && this->Get(index) != nullptr; }
	Titem *GetIfValid(size_t index) const { return index < this->GetPoolSize() ? this->Get(index) : nullptr; }

	/** Iterator over the valid items, in ascending order, rereading the pool's extent at each step. */
	struct Iterator {
		typedef Titem *value_type;
		typedef size_t difference_type;
		typedef std::forward_iterator_tag iterator_category;

		const RustPoolView *pool;
		size_t index;

		Iterator(const RustPoolView *pool, size_t index) : pool(pool), index(index) { this->ValidateIndex(); }
		bool operator==(const Iterator &other) const { return this->index == other.index; }
		Titem *operator*() const { return this->pool->Get(this->index); }
		Iterator &operator++() { this->index++; this->ValidateIndex(); return *this; }

	private:
		void ValidateIndex()
		{
			while (this->index < this->pool->GetPoolSize() && !this->pool->IsValidID(this->index)) this->index++;
			if (this->index >= this->pool->GetPoolSize()) this->index = Tindex::End().base();
		}
	};
	struct IterateWrapper {
		const RustPoolView *pool;
		size_t from;
		Iterator begin() const { return {this->pool, this->from}; }
		Iterator end() const { return {this->pool, Tindex::End().base()}; }
		bool empty() const { return this->begin() == this->end(); }
	};
	IterateWrapper Iterate(size_t from = 0) const { return {this, from}; }

	/** Iterator over the valid items of a derived view type, in ascending order, rereading the pool's extent at each step. */
	template <class TDerived>
	struct DerivedIterator {
		typedef TDerived *value_type;
		typedef size_t difference_type;
		typedef std::forward_iterator_tag iterator_category;

		const RustPoolView *pool;
		size_t index;

		DerivedIterator(const RustPoolView *pool, size_t index) : pool(pool), index(index) { this->ValidateIndex(); }
		bool operator==(const DerivedIterator &other) const { return this->index == other.index; }
		TDerived *operator*() const { return TDerived::Get(this->index); }
		DerivedIterator &operator++() { this->index++; this->ValidateIndex(); return *this; }

	private:
		void ValidateIndex()
		{
			while (this->index < this->pool->GetPoolSize() && !TDerived::IsValidID(this->index)) this->index++;
			if (this->index >= this->pool->GetPoolSize()) this->index = Tindex::End().base();
		}
	};
	template <class TDerived>
	struct DerivedIterateWrapper {
		const RustPoolView *pool;
		size_t from;
		DerivedIterator<TDerived> begin() const { return {this->pool, this->from}; }
		DerivedIterator<TDerived> end() const { return {this->pool, Tindex::End().base()}; }
		bool empty() const { return this->begin() == this->end(); }
	};
	template <class TDerived>
	DerivedIterateWrapper<TDerived> IterateDerived(size_t from = 0) const { return {this, from}; }
};

/** The place in PoolBase's registration, for PoolBase::Clean, of a pool with no C++ shell. */
struct RustRecordPoolBase final : PoolBase {
	RustPoolCore *const owner;

	RustRecordPoolBase(PoolType type, RustPoolCore *owner) : PoolBase(type), owner(owner) {}
	void CleanPool() override { openttd_rust_pool_clean(this->owner); }
};

/** Tag selecting two-phase binding, where record->shell stays null until PublishShell(). */
struct RustPoolUnboundTag {
	explicit RustPoolUnboundTag() = default;
};
inline constexpr RustPoolUnboundTag RUST_POOL_UNBOUND{};

/** Non-copyable typed link between a native shell and its Rust-owned record. */
template <class TRecord, class TShell>
struct RustRecordLink {
	TRecord *record = nullptr;

	constexpr RustRecordLink() = default;
	constexpr explicit RustRecordLink(TRecord *record) noexcept : record(record) {}
	RustRecordLink(const RustRecordLink &) = delete;
	RustRecordLink &operator=(const RustRecordLink &) = delete;
	RustRecordLink(RustRecordLink &&) = delete;
	RustRecordLink &operator=(RustRecordLink &&) = delete;

	TRecord *get() const noexcept { return this->record; }
	operator TRecord *() const noexcept { return this->record; }
	TRecord *operator->() const noexcept { return this->record; }
	TRecord &operator*() const noexcept { return *this->record; }
	explicit operator bool() const noexcept { return this->record != nullptr; }

	TShell *Shell() const noexcept
	{
		if (this->record == nullptr) return nullptr;
		if constexpr (std::is_same_v<std::remove_pointer_t<decltype(this->record->shell)>, TShell>) {
			return this->record->shell;
		} else {
			return reinterpret_cast<TShell *>(this->record->shell);
		}
	}

	void PublishShell(TShell *shell) noexcept
	{
		if (this->record == nullptr) return;
		if constexpr (std::is_same_v<std::remove_pointer_t<decltype(this->record->shell)>, TShell>) {
			this->record->shell = shell;
		} else {
			this->record->shell = reinterpret_cast<decltype(this->record->shell)>(shell);
		}
	}
};

/**
 * RAII binding and ownership handle for a pooled native shell's Rust record.
 * Retires the pool slot binding (idempotently) before invoking Deleter on destruction.
 */
template <class TPool, class TShell, class TRecord, auto Deleter>
struct RustPoolRecord {
	RustPoolRecord(TPool &pool, size_t index, TShell *shell, TRecord *record) noexcept
		: pool(&pool), link(record)
	{
		this->link.PublishShell(shell);
		if (record != nullptr) this->pool->BindRecord(index, shell, record);
	}

	RustPoolRecord(TPool &pool, size_t index, TShell *shell, TRecord *record, RustPoolUnboundTag) noexcept
		: pool(&pool), link(record)
	{
		if (record != nullptr) this->pool->BindRecord(index, shell, record);
	}

	RustPoolRecord(const RustPoolRecord &) = delete;
	RustPoolRecord &operator=(const RustPoolRecord &) = delete;
	RustPoolRecord(RustPoolRecord &&) = delete;
	RustPoolRecord &operator=(RustPoolRecord &&) = delete;

	~RustPoolRecord()
	{
		this->Retire();
		if (this->link.get() != nullptr) Deleter(this->link.get());
	}

	void Retire() noexcept
	{
		if (this->retired) return;
		this->retired = true;
		TRecord *rec = this->link.get();
		if (rec == nullptr || this->pool == nullptr) return;
		TShell *shell = this->link.Shell();
		if (shell == nullptr) {
			this->pool->RetireUnboundRecord(rec);
		} else {
			this->pool->RetireRecord(shell->index.base(), shell, rec);
		}
	}

	void PublishShell(TShell *shell) noexcept { this->link.PublishShell(shell); }
	TShell *Shell() const noexcept { return this->link.Shell(); }
	TRecord *get() const noexcept { return this->link.get(); }
	operator TRecord *() const noexcept { return this->link.get(); }
	TRecord *operator->() const noexcept { return this->link.get(); }
	TRecord &operator*() const noexcept { return *this->link.get(); }
	explicit operator bool() const noexcept { return static_cast<bool>(this->link); }

private:
	TPool *pool = nullptr;
	RustRecordLink<TRecord, TShell> link;
	bool retired = false;
};
#endif /* RUST_POOL_HPP */
