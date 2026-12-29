/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class Discovery extends GSController {
	function Start() {
		this.Sleep(10);
		print("DISC reloadgs level=" + GSController.GetSetting("level"));
		print("DISC reloadgs bonus=" + GSController.GetSetting("bonus"));
		this.Sleep(10);
		/* Fail on purpose: GameInstance::Died reports the URL of Game::info, which the rescan set. */
		local missing = null;
		missing.fail();
	}
}
