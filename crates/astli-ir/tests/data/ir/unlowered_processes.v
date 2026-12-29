// no top
// 25:5: astli does not lower a loop that no constant ends within 65,536 turns to hardware
// 12:23: astli does not lower a function that calls itself to hardware
// 29:15: astli does not lower a write to bits that an index picks where no clock holds the rest to hardware
// 31:3: astli does not lower a memory that another process writes too to hardware
// 32:3: astli does not lower a memory that another process writes too to hardware
// 34:3: astli does not lower a memory that another process writes too to hardware
// 35:3: astli does not lower a memory that another process writes too to hardware
// 36:3: astli does not lower a memory that another process writes too to hardware
// 37:3: astli does not lower a memory that another process writes too to hardware
// 44:3: astli does not lower a memory that another process writes too to hardware
// 45:3: astli does not lower a memory that another process writes too to hardware
// 48:3: astli does not lower a memory that another process writes too to hardware
// 49:3: astli does not lower a memory that another process writes too to hardware
// 53:3: astli does not lower a memory that another process writes too to hardware
// 55:3: astli does not lower a memory that another process writes too to hardware
// 56:3: astli does not lower a memory that another process writes too to hardware
// 58:3: astli does not lower a variable written both blocking and not, at an index to hardware
// 65:27: astli does not lower a function that writes an argument within an expression to hardware
// 71:12: astli does not lower a block's variable that is read before it is written to hardware
// 76:5: astli does not lower a static variable's initial value to hardware
// 78:3: astli does not lower a process that waits for more than two edges to hardware
// 83:3: astli does not lower an asynchronous reset that a condition decides to hardware
// 90:3: a process that waits for an edge of two signals and tests neither is not synthesizable
// 91:3: astli does not lower a register of both edges of its clock to hardware
// 92:3: astli does not lower an event with an `iff` to hardware
// 94:5: astli does not lower a wait within a process to hardware
// 97:25: a `fork` is not synthesizable
// 100:15: a `force` is not synthesizable
// 101:34: astli does not lower a `z` to hardware
// 103:5: astli does not lower an assertion that writes a variable to hardware
// 106:12: a call only simulation runs is not synthesizable
// 109:12: a named event is not synthesizable
