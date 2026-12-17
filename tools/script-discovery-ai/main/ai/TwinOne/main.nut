/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends AIController {
	function Start() {
		print("DISC twin v1");
		while (true) this.Sleep(100);
	}
}
