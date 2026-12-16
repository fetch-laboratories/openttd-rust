/* OpenTTD-Rust admin protocol evidence, licensed under GPLv2. */
/* Each admin-port event is sent back to the admins with GSAdmin.Send. A table
 * with a "rename" company ID first renames that company to its "name". */
class AdminProtocolEcho extends GSController {
	function Start()
	{
		while (true) {
			while (GSEventController.IsEventWaiting()) {
				local event = GSEventController.GetNextEvent();
				if (event.GetEventType() != GSEvent.ET_ADMIN_PORT) continue;
				local data = GSEventAdminPort.Convert(event).GetObject();
				if (typeof data == "table" && "rename" in data) {
					local mode = GSCompanyMode(data.rename);
					data.renamed <- GSCompany.SetName(data.name);
				}
				GSAdmin.Send(data);
			}
			this.Sleep(1);
		}
	}
}
