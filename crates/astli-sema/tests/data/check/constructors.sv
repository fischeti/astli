// What a constructor makes is given only to what holds it: `new[n](a)` to a
// dynamic array of elements equivalent to `a`'s, and a shallow copy, `new h`,
// to a handle. The arguments of `new` run with the design, so none is asked
// for a value.
package p;
  typedef enum logic [1:0] {Idle, Busy} state_e;

  class item;
    int n;
  endclass

  class sampled;
    covergroup cg (int n);
      coverpoint n;
    endgroup

    function new(string s, int q [$]);
      cg = new(s.atoi() + q.size());
    endfunction
  endclass

  function automatic void good(item h, int a [3], int b [$]);
    int q [];
    item handles [];
    item copy = new h;
    sampled s = new("4", '{1, 2});
    q = new [4];
    q = new [4] (a);
    q = new [4] (b);
    q = new [q.size() + 1] (q);
    q = new [2] ('{1, 2});
    handles = new [2] ('{default: null});
    void'($system("ls"));
  endfunction

  function automatic void bad(item h, int a [3], byte b [], logic [31:0] c [$]);
    int n;
    int seed;
    int q [];
    string s;
    state_e state;
    // Elements are copied, not converted.
    q = new [3] (b);
    q = new [3] (c);
    n = new [4] (a);
    s = new [4] (a);
    n = new h;
    state = $system("ls");
    state = $dist_normal(seed, 10, 2);
    s = $system("ls");
  endfunction
endpackage
