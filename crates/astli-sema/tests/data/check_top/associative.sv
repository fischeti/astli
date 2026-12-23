// An associative array takes only one of equivalent keys and elements, or a
// pattern, and is given to nothing else; its entries and its keys are
// checked as any value is.
module top;
  typedef enum logic [1:0] {Idle, Busy} state_e;

  int by_name [string];
  int same_name [string];
  int by_id [int];
  int by_word [bit signed [31:0]];
  int by_any [*];
  logic [7:0] narrow [string];
  state_e states [string];
  int rows [string][4];
  int fixed [4];
  int dynamic [];
  int queue [$];
  int count;
  string text;
  state_e state;

  function automatic int total(int counts [string]);
    return counts.num();
  endfunction

  initial begin
    // Each of these is right.
    by_name = same_name;
    by_id = by_word;
    by_name = '{"a": 1, "b": 2, default: 0};
    by_name = '{};
    rows = '{"a": '{1, 2, 3, 4}, default: '{default: 0}};
    rows["a"] = fixed;
    count = by_name["a"] + total(by_name);
    count = by_name.exists("a");
    foreach (by_name[key]) text = key;
    foreach (rows[key, column]) begin
      text = key;
      count = column;
    end
    // None of these is.
    by_name = by_id;
    by_name = by_any;
    by_name = narrow;
    by_name = fixed;
    by_name = queue;
    by_name = 0;
    by_name = {1, 2};
    fixed = by_name;
    dynamic = by_name;
    queue = by_name;
    count = by_name;
    text = by_name;
    count = total(by_id);
    states["a"] = 2'd1;
    rows["a"] = 1;
    foreach (by_name[key]) count = key;
    foreach (rows[key, column]) state = column;
  end
endmodule
