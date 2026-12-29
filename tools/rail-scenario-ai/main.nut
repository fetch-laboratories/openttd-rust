require("parameters.nut");
class MigrationRails extends AIController {
	function Start() {
		AIController.SetCommandDelay(1);
		if (RAIL_ACTION == "reservation") {
			print("RAIL-COMMAND skip=" + AIOrder.SkipToOrder(8, 0));
			print("RAIL-COMMAND remove-signal=" + AIRail.RemoveSignal(3287, 3415));
			print("RAIL-COMMAND pbs=" + AIRail.BuildSignal(3287, 3415, AIRail.SIGNALTYPE_PBS));
			print("RAIL-COMMAND opposing-pbs=" + AIRail.BuildSignal(4183, 4311, AIRail.SIGNALTYPE_PBS));
		}
		while (true) {
			while (AIEventController.IsEventWaiting()) {
				local event = AIEventController.GetNextEvent();
				if (event.GetEventType() == AIEvent.ET_VEHICLE_CRASHED) {
					local crash = AIEventVehicleCrashed.Convert(event);
					print("RAIL-CRASH " + crash.GetVehicleID() + " " + crash.GetCrashReason() + " " + crash.GetCrashSite());
				}
			}
			this.Sleep(1);
		}
	}
}
