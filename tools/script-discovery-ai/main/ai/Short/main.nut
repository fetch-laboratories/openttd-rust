/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends AIController {
	function Start() {
		print("DISC short");
		while (true) this.Sleep(100);
	}
}
