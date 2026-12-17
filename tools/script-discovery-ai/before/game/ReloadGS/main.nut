/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends GSController {
	function Start() {
		this.Sleep(10);
		print("DISC reloadgs level=" + GSController.GetSetting("level"));
		while (true) this.Sleep(100);
	}
}
