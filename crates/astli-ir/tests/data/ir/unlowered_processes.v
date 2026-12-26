// no top
// 24:5: astli does not lower a loop that no constant ends within 65,536 turns to hardware
// 12:23: astli does not lower a function that calls itself to hardware
// 28:15: astli does not lower a write to bits that an index picks where no clock holds the rest to hardware
// 30:3: astli does not lower a memory that another process writes too to hardware
// 31:3: astli does not lower a memory that another process writes too to hardware
// 33:3: astli does not lower a variable written both blocking and not, at an index to hardware
// 40:27: astli does not lower a function that writes an argument within an expression to hardware
// 46:12: astli does not lower a block's variable that is read before it is written to hardware
// 51:5: astli does not lower a static variable's initial value to hardware
// 53:3: astli does not lower a process that waits for more than two edges to hardware
// 57:3: astli does not lower an asynchronous reset to a value that is no constant to hardware
// 63:3: astli does not lower an asynchronous reset to a value that is no constant to hardware
// 66:3: astli does not lower an asynchronous reset to a value that is no constant to hardware
// 69:3: astli does not lower an asynchronous reset to a value that is no constant to hardware
// 72:3: a process that waits for an edge of two signals and tests neither is not synthesizable
// 73:3: astli does not lower a register of both edges of its clock to hardware
// 74:3: astli does not lower an event with an `iff` to hardware
// 76:5: astli does not lower a wait within a process to hardware
// 79:25: a `fork` is not synthesizable
// 82:15: a `force` is not synthesizable
// 83:34: astli does not lower a `z` to hardware
// 85:5: astli does not lower an assertion that writes a variable to hardware
// 88:12: a call only simulation runs is not synthesizable
// 91:12: a named event is not synthesizable
