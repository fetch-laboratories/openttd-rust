/* OpenTTD-Rust generation evidence, licensed under GPLv2. */
class GenerationCap extends GSController {
	iters = 0;
	function Start() { while (true) this.iters += 1; }
	function Save() { return { iters = this.iters }; }
}
