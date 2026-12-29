/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
import("util.DiscoveryUtil", "DiscoveryUtil", 2);
class Discovery extends AIController {
	function Start() {
		print("DISC useslib");
		print("DISC lib " + DiscoveryUtil.Version());
		while (true) this.Sleep(100);
	}
}
