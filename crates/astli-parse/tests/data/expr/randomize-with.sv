// `randomize() with` takes constraints, where an array method's `with`
// takes an expression in parentheses. Before the constraints, parentheses
// hold the names they may restrict.
module m;
  initial begin
    ok = std::randomize(x) with { x < 4; x > 0; };
    ok = obj.randomize() with (a) { a -> b; };
    ok = obj.randomize() with (a, \b ) { a -> b; };
    ok = obj.randomize() with () { a -> b; };
    n = q.sum() with (int'(item));
  end
endmodule
