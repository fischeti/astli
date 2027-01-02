// A `randc` variable takes its values in turn, so it is in no `dist`, no soft
// constraint and no `solve … before`; any other constraint may read it.
class packet;
  rand int a, b;
  randc bit [3:0] id;
  constraint good {
    solve a before b;
    soft a > 4;
    a dist {1 := 1, [2:id] :/ 2};
    id != 3;
    b > id;
  }
  constraint bad {
    solve a before id;
    soft id > 4;
    id dist {1 := 1, 2 := 2};
  }
  function void f(packet other);
    void'(other.randomize() with { soft id == 2; });
  endfunction
endclass
