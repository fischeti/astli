// A class with parameters is named with them before `::` outside itself, and
// a forward typedef is of a type its scope defines.
package p;
  typedef class later;
  typedef nowhere;
  typedef class nowhere_class;

  class table_of #(parameter int N = 4);
    typedef logic [N-1:0] row_t;
    static int count;
    extern static function int size();
    static function int total();
      return table_of::count + N;
    endfunction
  endclass

  function int table_of::size();
    return table_of::count;
  endfunction

  typedef table_of default_table;

  class later;
    static int n;
  endclass

  function automatic int f();
    table_of#()::row_t a;
    table_of#(8)::row_t b;
    table_of::row_t c;
    return later::n + default_table::count + table_of#(2)::count + table_of::count;
  endfunction
endpackage

module m;
  int n = p::table_of::total();
  int k = p::table_of#(3)::total();
endmodule
