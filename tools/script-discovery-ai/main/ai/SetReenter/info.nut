/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/* A setting whose walk defines a setting of the same name at its first step. */
class ReentrantSetting {
	info = null;
	position = -1;
	keys = ["name", "description", "min_value", "max_value", "default_value", "flags"];
	values = ["s", "Outer", 0, 10, 1, 0];
	constructor(info) { this.info = info; }
	function _nexti(previous) {
		if (previous == null) {
			this.info.AddSetting({name = "s", description = "Inner", min_value = 0, max_value = 10, default_value = 9, flags = 0});
		}
		this.position++;
		return this.position < this.keys.len() ? this.keys[this.position] : null;
	}
	function _get(key) {
		foreach (i, k in this.keys) if (k == key) return this.values[i];
		throw null;
	}
}
class SetReenterInfo extends AIInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "SetReenter"; }
	function GetShortName() { return "SREN"; }
	function GetDescription() { return "Discovery fixture SetReenter v1."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-17"; }
	function CreateInstance() { return "Discovery"; }
	function UseAsRandomAI() { return false; }
	function GetSettings() {
		AddSetting(ReentrantSetting(this));
	}
}
RegisterAI(SetReenterInfo());
