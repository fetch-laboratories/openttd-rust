/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends AIController {
	function Start() {
		print("DISC settings");
		foreach (name in ["flag", "ranged", "medium", "a_b_c", "missing"]) print("DISC setting " + name + "=" + AIController.GetSetting(name));
		while (true) this.Sleep(100);
	}
}
