/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/* Yields its keys in order; each value is looked up by its key. */
class PairIterator {
	keys = null;
	values = null;
	position = -1;
	constructor(k, v) { this.keys = k; this.values = v; }
	function _nexti(previous) {
		this.position++;
		return this.position < this.keys.len() ? this.keys[this.position] : null;
	}
	function _get(key) {
		foreach (i, k in this.keys) if (k == key) return this.values[i];
		throw null;
	}
}
class LabelIterInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "LabelIter"; }
	function GetShortName() { return "LITR"; }
	function GetDescription() { return "Discovery fixture LabelIter v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting({name = "s", description = "Iterated labels", min_value = 0, max_value = 10, default_value = 0, flags = CONFIG_NONE});
		try { AddLabels("s", PairIterator(["_0", "_1"], ["zero", 1])); } catch (e) { print("DISC labeliter first failed"); }
		AddLabels("s", {_2 = "two"});
		print("DISC labeliter second accepted");
	}
}
RegisterAI(LabelIterInfo());
