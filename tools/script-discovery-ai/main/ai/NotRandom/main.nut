/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends AIController {
	function Start() {
		print("DISC notrandom");
		while (true) this.Sleep(100);
	}
}
