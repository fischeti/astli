// A use of a `let` is held to its formals as a call is, its arguments and
// what it is given to are checked, and what it leaves unknown is told where
// it stands.
module top (output int y);
  typedef enum logic [1:0] {Idle, Busy} state_e;
  typedef struct {int id;} entry_t;

  let max(a, b) = (a > b) ? a : b;
  let next(state_e s = Idle) = s;
  let same(x, y) = x == y;
  let extend(x, W) = W'(x);
  let seeded(x) = x + $get_coverage();
  let four = 4;

  state_e state;
  entry_t entry;
  string text;
  logic [7:0] narrow;
  logic [four-1:0] sized;

  initial begin
    // Each of these is right.
    y = max(y, 3);
    state = next();
    state = next(2'd1);
    text = max(text, text);
    state = max(state, Busy);
    y = same(entry, entry);
    // None of these is.
    y = max(y);
    y = max(1, 2, 3);
    y = max(1, .c(2), .b(3));
    y = max(1, .b(2), .b(3));
    state = max(state, 2'd1);
    y = max(text, text);
    y = max(entry, entry);
    y = max(text & 1, 2);
    // Nor does astli read these.
    y = extend(narrow, 16);
    y = seeded(1) + seeded(2);
    sized = '0;
  end

  // A `let` and its defaults read what is around it where it stands, not
  // where it is used.
  let busy(s = state) = max(s, state);
  if (1) begin : g_inner
    string state;
    state_e copy;
    string wrong;
    initial begin
      copy = busy();
      copy = busy(Idle);
      wrong = busy();
    end
  end

  // Recursion, which the standard does not allow, has no type.
  let endless(x) = endless(x) + endless(x);
  let growing(x) = growing({x, 1'b0}) + growing({x, 1'b1});
  initial y = endless(narrow) + growing(narrow);
endmodule
