/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
class MigrationStringsGS extends GSController {
	function Show(name, text) {
		local sign = GSSign.BuildSign(GSMap.GetTileIndex(6, 6), text);
		print("HOST gs " + GSController.GetTick() + " strings " + name + ": " + GSSign.GetName(sign) + " " + GSError.GetLastError());
	}
	function Start() {
		if (GSText.rawin("STR_PLAIN")) {
			this.Show("plain", GSText(GSText.STR_PLAIN));
			foreach (count in [1, 2, 5]) {
				this.Show("plural " + count, GSText(GSText.STR_PLURAL, count));
				this.Show("english plural " + count, GSText(GSText.STR_ENGLISH_PLURAL, count));
			}
			this.Show("order", GSText(GSText.STR_ORDER, 3, 4000));
			this.Show("nested", GSText(GSText.STR_NESTED, GSText(GSText.STR_INNER, -7), 8));
			this.Show("raw", GSText(GSText.STR_RAW, "words"));
			this.Show("untranslated", GSText(GSText.STR_UNTRANSLATED));
			this.Show("differs", GSText(GSText.STR_DIFFERS, 12));
			this.Show("undefined command", GSText(GSText.STR_UNDEFINED_COMMAND));
			this.Show("empty", GSText(GSText.STR_EMPTY));
			this.Show("long line", GSText(GSText.STR_LONG_LINE));
			/* An ID that no string has. Without strings the original reads through a null pointer. */
			this.Show("unknown", GSText(500));
		} else {
			print("HOST gs " + GSController.GetTick() + " strings none");
		}
		while (true) {
			this.Sleep(50);
			print("HOST gs " + GSController.GetTick() + " strings idle");
		}
	}
}
