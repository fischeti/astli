// A call in a constant function whose effect sema does not apply leaves
// the function's variables unknown, and so what it returns, for the
// reason the call was not run: as a statement, and in an expression whose
// value goes elsewhere. One that writes nothing leaves them as they are:
// `CalledForNothing` and `UnknownApart` are known, so not listed.
package p;
  int outside[$];
  import "DPI-C" function int foreign(int n);

  function automatic int writes(output int n);
    n = 5;
    return 1;
  endfunction
  function automatic void adds(inout int n);
    n += 5;
  endfunction
  function automatic void increments(ref int n);
    n++;
  endfunction
  function automatic void ignores(int n);
    int kept = n;
  endfunction
  function automatic int same(int n);
    return n;
  endfunction
  task automatic assigns(output int n);
    n = 5;
  endtask

  // Known: nothing is written but by what sema runs.
  function automatic int called_for_nothing();
    int n = 1;
    ignores(n);
    same(n);
    void'(same(n));
    return n;
  endfunction
  localparam int CalledForNothing = called_for_nothing();
  // Known in part: an unknown value that writes nothing hides only itself.
  function automatic int unknown_apart();
    int random = $urandom;
    return 3;
  endfunction
  localparam int UnknownApart = unknown_apart();

  // Arguments written back.
  function automatic int with_output();
    int n;
    writes(n);
    return n;
  endfunction
  localparam int WithOutput = with_output();
  function automatic int with_inout();
    int n;
    adds(n);
    return n;
  endfunction
  localparam int WithInout = with_inout();
  function automatic int with_ref();
    int n;
    increments(n);
    return n;
  endfunction
  localparam int WithRef = with_ref();
  function automatic int in_expression();
    int n;
    int status = writes(n);
    return n;
  endfunction
  localparam int InExpression = in_expression();
  function automatic int by_system_function();
    int n;
    int status = $sscanf("5", "%d", n);
    return n;
  endfunction
  localparam int BySystemFunction = by_system_function();

  // What is no function sema runs.
  function automatic int by_task();
    int n;
    assigns(n);
    return n;
  endfunction
  localparam int ByTask = by_task();
  function automatic int by_foreign();
    foreign(1);
    return 1;
  endfunction
  localparam int ByForeign = by_foreign();

  // Methods.
  function automatic int sorted();
    int q[$] = {3, 1, 2};
    q.sort();
    return q[0];
  endfunction
  localparam int Sorted = sorted();
  function automatic int reversed();
    int q[$] = {3, 1, 2};
    q.reverse();
    return q[0];
  endfunction
  localparam int Reversed = reversed();
  function automatic byte put();
    string s = "abc";
    s.putc(0, "z");
    return "a";
  endfunction
  localparam byte Put = put();
  function automatic int pushed_nested();
    int q[$][$] = '{'{1, 2}};
    q[0].push_back(3);
    return 2;
  endfunction
  localparam int PushedNested = pushed_nested();
  function automatic int popped_nested();
    int q[$][$] = '{'{1, 2}};
    int first = q[0].pop_front();
    return 2;
  endfunction
  localparam int PoppedNested = popped_nested();
  function automatic int pushed_outside();
    outside.push_back(1);
    return 1;
  endfunction
  localparam int PushedOutside = pushed_outside();
  function automatic int deleted_somewhere();
    int q[$] = {1, 2};
    q.delete($urandom);
    return q.size();
  endfunction
  localparam int DeletedSomewhere = deleted_somewhere();
  // A `let` is not evaluated, and what it stands for may write.
  let taken(q) = q.pop_front();
  function automatic int popped_by_let();
    int q[$] = {1, 2};
    int first = taken(q);
    return q.size();
  endfunction
  localparam int PoppedByLet = popped_by_let();
  // A queue that grows without end spends the budget.
  function automatic int filled();
    int q[$];
    while (1) q.push_back(1);
    return q.size();
  endfunction
  localparam int Filled = filled();
  // So does a function that calls itself for a variable's first value, or for
  // an argument's default, twice each time.
  function automatic int declares();
    int again = declares() + declares();
  endfunction
  localparam int Declares = declares();
  function automatic int defaults(int again = defaults() + defaults());
  endfunction
  localparam int Defaults = defaults();
endpackage

// A queue an interface declares is no variable of the function's.
interface pool_if;
  int items[$];
endinterface

module pooled (pool_if pool);
  function automatic int pushed();
    pool.items.push_back(1);
    return 1;
  endfunction
  localparam int Pushed = pushed();
  function automatic int popped();
    int first = pool.items.pop_front();
    return 1;
  endfunction
  localparam int Popped = popped();
endmodule
