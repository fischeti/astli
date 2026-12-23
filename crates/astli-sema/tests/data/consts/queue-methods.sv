// The methods of a queue that change it, run in a constant function: on a
// variable, a member, an element of a fixed array or the function's own
// name. An index outside the queue, or with an unknown bit, changes
// nothing; a bounded queue drops what its bound leaves out; an empty one
// pops what its element type starts with. `digits` writes a queue as a
// decimal number, its first element the first digit.
package p;
  typedef int queue_t[$];
  typedef struct {
    int items[$];
    int count;
  } bag_t;

  function automatic int digits(int q[$]);
    digits = 0;
    foreach (q[i]) digits = digits * 10 + q[i];
  endfunction

  function automatic int pushed();
    int q[$];
    q.push_back(1);
    q.push_back(2);
    q.push_front(3);
    return digits(q);
  endfunction
  localparam int Pushed = pushed();  // 312

  function automatic int inserted(logic [31:0] at);
    int q[$] = {1, 2, 3};
    q.insert(at, 9);
    return digits(q);
  endfunction
  localparam int InsertedFirst = inserted(0);  // 9123
  localparam int InsertedLast = inserted(3);  // 1239
  localparam int InsertedPast = inserted(4);  // 123
  localparam int InsertedBefore = inserted(-1);  // 123
  localparam int InsertedNowhere = inserted('x);  // 123

  function automatic int deleted(logic [31:0] at);
    int q[$] = {1, 2, 3};
    q.delete(at);
    return digits(q);
  endfunction
  localparam int DeletedFirst = deleted(0);  // 23
  localparam int DeletedLast = deleted(2);  // 12
  localparam int DeletedPast = deleted(3);  // 123
  localparam int DeletedNowhere = deleted('x);  // 123

  function automatic int emptied();
    int q[$] = {1, 2, 3};
    int d[] = '{1, 2, 3};
    int e[$] = {1};
    q.delete();
    d.delete();
    e.delete;
    return q.size() + d.size() + e.size();
  endfunction
  localparam int Emptied = emptied();  // 0

  // 4 is dropped at the back, and 3 by what goes in before it.
  function automatic int bounded();
    int back[$:2] = {1, 2, 3};
    int front[$:2] = {1, 2, 3};
    int middle[$:2] = {1, 2, 3};
    back.push_back(4);
    front.push_front(4);
    middle.insert(1, 4);
    return (digits(back) * 1000 + digits(front)) * 1000 + digits(middle);
  endfunction
  localparam int Bounded = bounded();  // 123412142

  // Each `pop` runs once, wherever it stands.
  function automatic int popped();
    int table_[4] = '{5, 6, 7, 8};
    int q[$] = {1, 2, 3, 4, 5};
    int first = q.pop_front();
    int last = q.pop_back();
    int looked_up = table_[q.pop_front()];
    void'(q.pop_front());
    return ((first * 10 + last) * 10 + looked_up) * 10 + digits(q);
  endfunction
  localparam int Popped = popped();  // 1574

  function automatic int rotated();
    int q[$] = {1, 2, 3};
    q.push_back(q.pop_front());
    return digits(q);
  endfunction
  localparam int Rotated = rotated();  // 231

  function automatic logic [3:0] popped_empty();
    logic [3:0] q[$];
    return q.pop_front();
  endfunction
  localparam logic [3:0] PoppedEmpty = popped_empty();  // x

  function automatic int drained();
    int q[$] = {1, 2, 3};
    drained = 0;
    while (q.size() > 0) drained += q.pop_back();
  endfunction
  localparam int Drained = drained();  // 6

  // Without parentheses, in an expression as in a statement.
  function automatic int bare();
    int q[$] = {1, 2, 3, 4};
    int first = q.pop_front;
    q.pop_back;
    return first * 100 + digits(q);
  endfunction
  localparam int Bare = bare();  // 123

  function automatic int printed();
    int q[$] = {1, 2, 3};
    $display("%0d", q.pop_front());
    return digits(q);
  endfunction
  localparam int Printed = printed();  // 23

  function automatic int held();
    bag_t bag;
    int rows[2][$];
    bag.items.push_back(4);
    rows[1].push_back(300);
    rows[1].push_back(5);
    return bag.items.size() * 10 + rows[1].size() + rows[0].size();
  endfunction
  localparam int Held = held();  // 12

  function automatic queue_t returned();
    returned.push_back(3);
    returned.push_back(4);
  endfunction
  localparam int Returned = digits(returned());  // 34

  // An item is converted to the element type.
  function automatic int narrowed();
    byte q[$];
    q.push_back(300);
    return q[0];
  endfunction
  localparam int Narrowed = narrowed();  // 44
endpackage
