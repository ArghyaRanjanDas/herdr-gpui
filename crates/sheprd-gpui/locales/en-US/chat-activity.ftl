# A chat's header once a turn is over: how the last one ended.
chat-activity-completed = Completed
chat-activity-stopped = Stopped
# The working row while the agent waits on the user: where to answer it.
chat-activity-review = Review the request below
chat-activity-answer-below = Answer in the terminal below
chat-activity-answer-terminal = Answer in the agent's terminal

chat-activity-tools-count = { $count ->
    [one] 1 tool call
   *[other] { $count } tool calls
    }
chat-activity-tools-grouped = By tool
chat-activity-tools-timeline = Timeline
chat-activity-tools-latest = Latest
# The tool pane's header: how many of the turn's calls stand in each state.
chat-activity-tools-running = { $count } running
chat-activity-tools-pending = { $count } waiting
chat-activity-tools-failed = { $count } failed
