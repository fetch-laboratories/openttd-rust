/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends GSController {
	function Start() {
		this.Sleep(10);
		print("DISC reloadgs level=" + GSController.GetSetting("level"));
		print("DISC reloadgs bonus=" + GSController.GetSetting("bonus"));
		while (true) this.Sleep(100);
	}
}
