// `new` by itself has no type, only what it is given to; but `new[n](a)` is
// a dynamic array of what `a` holds, and `new h`, a shallow copy, a handle
// of the class `h` is declared with. `$system`, a distribution and a
// random variable's `rand_mode` return an `int`.
package p;
  class item;
    int n;
  endclass

  class user;
    int sized [], fixed [3], q [$];
    item handles [], made, table_of [string];
    int status, seed;
    rand logic [7:0] weight;

    function void run();
      sized = new [4];
      sized = new [4] (fixed);
      sized = new [q.size() + 1] (q);
      sized = new [2] ('{1, 2});
      made = new;
      made = new made;
      made = new table_of["a"];
      status = $system("ls");
      status = $dist_normal(seed, 10, 2) + $dist_t(seed, 3);
      status = weight.rand_mode();
    endfunction
  endclass
endpackage
