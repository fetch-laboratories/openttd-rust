/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file news_table.h The native news, string, error message, network chat and text message entries that Rust calls, bound once for the process. */
#ifndef RUST_NEWS_TABLE_H
#define RUST_NEWS_TABLE_H
#include "news_ffi.h"
#include "abi-table-news.h"
extern "C" void openttd_rust_news_bind(const OpenTTDNewsServices *services);
#endif /* RUST_NEWS_TABLE_H */
