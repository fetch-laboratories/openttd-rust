/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends AIController {
	function Start() {
		print("DISC reload v3");
		foreach (name in ["ingame", "fixed"]) print("DISC reload " + name + "=" + AIController.GetSetting(name));
		while (true) this.Sleep(100);
	}
}
