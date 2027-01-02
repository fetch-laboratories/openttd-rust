/* OpenTTD-Rust generation evidence, licensed under GPLv2. */
class GenerationSleep extends GSController {
	wakes = 0;
	function Start() { while (true) { this.wakes += 1; this.Sleep(1); } }
	function Save() { return { wakes = this.wakes }; }
}
