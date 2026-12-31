/* OpenTTD-Rust window evidence, licensed under GPLv2. */
class GuiObjectivesInfo extends GSInfo {
	function GetAuthor() { return "OpenTTD-Rust"; }
	function GetName() { return "GuiObjectives"; }
	function GetShortName() { return "GuOb"; }
	function GetDescription() { return "Changes goals, pages and league tables when a page's button is pushed."; }
	function GetVersion() { return 1; }
	function GetAPIVersion() { return "15"; }
	function GetDate() { return "2026-12-31"; }
	function CreateInstance() { return "GuiObjectives"; }
}
RegisterGS(GuiObjectivesInfo());
