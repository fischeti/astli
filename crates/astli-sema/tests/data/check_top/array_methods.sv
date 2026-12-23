// What an array method returns is checked where it is given, and so are the
// operators in its `with` clause, whose iterator is an element of the array.
module top;
  typedef enum logic {Idle, Busy} state_e;
  typedef struct {int id; string name;} entry_t;

  int numbers [$];
  int fixed [4];
  string names [string];
  entry_t entries [$];
  state_e state;
  int count;
  string text;
  logic flag;

  initial begin
    // Each of these is right.
    numbers = fixed.find with (item > 5);
    numbers = names.find with (item != "a").size;
    names = names.map with (item.toupper());
    entries = entries.find_first(e, at) with (e.id == e.at);
    count = entries.sum with (item.id);
    count = names.find_index with (item == "a").size();
    fixed = fixed.map(v) with (v + fixed[v.index]);
    entries.sort with (item.name);
    // None of these is.
    count = fixed.find with (item > 5);
    count = fixed.max;
    state = fixed.unique;
    text = fixed.sum;
    state = fixed.sum with (item + 1);
    count = entries.sum with (item.name);
    flag = names.find with (item & 1).size() > 0;
    numbers = entries.find_index with (item.identity == 1);
  end
endmodule
