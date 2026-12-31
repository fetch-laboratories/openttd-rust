/* OpenTTD-Rust window evidence, licensed under GPLv2. */
/* The scenario `gui-game-script` pushes the button "Go on" of a story page, and each push takes
 * the next of `works`. An answer to the last question shows the first page again. */
class GuiObjectives extends GSController {
	everyone = GSCompany.COMPANY_INVALID;
	player = GSCompany.COMPANY_FIRST;
	first = null;
	second = null;
	changing = null;
	added = null;
	goal = null;
	table = null;
	row = null;
	works = null;
	done = 0;

	function Start();
}

function GuiObjectives::Start()
{
	this.first = GSStoryPage.New(this.everyone, "The first page");
	this.GoOn(this.first);
	this.changing = GSStoryPage.NewElement(this.first, GSStoryPage.SPET_TEXT, 0, "Nothing has changed yet.");
	this.second = GSStoryPage.New(this.everyone, "The second page");
	this.GoOn(this.second);
	GSGoal.New(this.everyone, "Carry coal", GSGoal.GT_NONE, 0);
	this.table = GSLeagueTable.New(GSText(GSText.STR_TABLE, this.player), "The header", "The footer");
	GSLeagueTable.NewElement(this.table, 20, this.player, "The player", "20", GSLeagueTable.LINK_NONE, 0);
	GSLeagueTable.NewElement(this.table, 10, this.everyone, "Nobody", "10", GSLeagueTable.LINK_NONE, 0);

	this.works = [
		ChangeElement, AddElement, RemoveElement, ChangeTitle, AddPage, RemovePage,
		AskQuestion, Inform, Warn, ShowError, AskTwice,
		AddGoal, CompleteGoal, RemoveGoal,
		RenameCompany, AddRow, RaiseRow, RemoveRow,
		ShowSecond, AskLast,
	];
	while (true) {
		while (GSEventController.IsEventWaiting()) {
			local event = GSEventController.GetNextEvent();
			switch (event.GetEventType()) {
				case GSEvent.ET_STORYPAGE_BUTTON_CLICK:
					if (this.done == this.works.len()) break;
					/* A work waits for its commands, which it cannot do below `call`. */
					local work = this.works[this.done++].bindenv(this);
					work();
					break;

				case GSEvent.ET_GOAL_QUESTION_ANSWER:
					event = GSEventGoalQuestionAnswer.Convert(event);
					GSLog.Info("question " + event.GetUniqueID() + " answered " + event.GetButton());
					if (event.GetUniqueID() == 5) GSStoryPage.Show(this.first);
					break;
			}
		}
		this.Sleep(1);
	}
}

function GuiObjectives::GoOn(page)
{
	local look = GSStoryPage.MakePushButtonReference(GSStoryPage.SPBC_GREEN, GSStoryPage.SPBF_NONE);
	GSStoryPage.NewElement(page, GSStoryPage.SPET_BUTTON_PUSH, look, "Go on");
}

function GuiObjectives::ChangeElement()
{
	GSStoryPage.UpdateElement(this.changing, 0, "This text is new, and it is so long that the page has to break it into several lines, below which there is something else.");
}

function GuiObjectives::AddElement()
{
	this.added = GSStoryPage.NewElement(this.first, GSStoryPage.SPET_LOCATION, GSMap.GetTileIndex(40, 40), "A place");
}

function GuiObjectives::RemoveElement()
{
	GSStoryPage.RemoveElement(this.added);
}

function GuiObjectives::ChangeTitle()
{
	GSStoryPage.SetTitle(this.first, "The first page, with a new title");
}

function GuiObjectives::AddPage()
{
	this.added = GSStoryPage.New(this.everyone, "The last page");
}

function GuiObjectives::RemovePage()
{
	GSStoryPage.Remove(this.added);
}

function GuiObjectives::AskQuestion()
{
	GSGoal.Question(1, this.player, "Is this a question?", GSGoal.QT_QUESTION, GSGoal.BUTTON_YES);
}

function GuiObjectives::Inform()
{
	GSGoal.Question(2, this.player, "This informs, in a text that is so long that it takes two lines or more of the window.", GSGoal.QT_INFORMATION, GSGoal.BUTTON_OK | GSGoal.BUTTON_CLOSE);
}

function GuiObjectives::Warn()
{
	GSGoal.Question(3, this.player, "This warns.", GSGoal.QT_WARNING, GSGoal.BUTTON_CANCEL | GSGoal.BUTTON_RETRY | GSGoal.BUTTON_SURRENDER);
}

function GuiObjectives::ShowError()
{
	GSGoal.Question(4, this.player, "This is an error.", GSGoal.QT_ERROR, 0);
}

/* Two questions of one number, each in a window of its own. */
function GuiObjectives::AskTwice()
{
	GSGoal.Question(6, this.player, "This question comes first.", GSGoal.QT_QUESTION, GSGoal.BUTTON_NO);
	GSGoal.Question(6, this.player, "This one has the same number, and lies above it.", GSGoal.QT_WARNING, GSGoal.BUTTON_OK);
}

function GuiObjectives::AddGoal()
{
	this.goal = GSGoal.New(this.everyone, "Carry mail", GSGoal.GT_TILE, GSMap.GetTileIndex(40, 40));
}

function GuiObjectives::CompleteGoal()
{
	GSGoal.SetProgress(this.goal, "all of it");
	GSGoal.SetCompleted(this.goal, true);
}

function GuiObjectives::RemoveGoal()
{
	GSGoal.Remove(this.goal);
}

function GuiObjectives::RenameCompany()
{
	local mode = GSCompanyMode(this.player);
	GSCompany.SetName("Quite Another Company");
}

function GuiObjectives::AddRow()
{
	this.row = GSLeagueTable.NewElement(this.table, 5, this.player, "A row whose text is so long that the table has to become wider than it was before", "5", GSLeagueTable.LINK_NONE, 0);
}

function GuiObjectives::RaiseRow()
{
	GSLeagueTable.UpdateElementScore(this.row, 30, "30");
}

function GuiObjectives::RemoveRow()
{
	GSLeagueTable.RemoveElement(this.row);
}

function GuiObjectives::ShowSecond()
{
	GSStoryPage.Show(this.second);
}

function GuiObjectives::AskLast()
{
	GSGoal.Question(5, this.player, "Shall the first page come back?", GSGoal.QT_QUESTION, GSGoal.BUTTON_NO | GSGoal.BUTTON_YES);
}
