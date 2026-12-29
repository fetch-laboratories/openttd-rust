/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends AIController {
	function Start() {
		print("DISC setreenter");
		print("DISC setting s=" + AIController.GetSetting("s"));
		while (true) this.Sleep(100);
	}
}
