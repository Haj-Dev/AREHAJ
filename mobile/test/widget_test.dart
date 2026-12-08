import 'package:app/main.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('application opens on the login page', (tester) async {
    await tester.pumpWidget(const MyApp());

    expect(find.text('Welcome back'), findsOneWidget);
    expect(find.byKey(const Key('login-server-field')), findsOneWidget);
    expect(find.byKey(const Key('login-email-field')), findsOneWidget);
    expect(find.byKey(const Key('login-password-field')), findsOneWidget);
  });

  testWidgets('login page reports an invalid server address', (tester) async {
    await tester.pumpWidget(const MyApp());

    await tester.enterText(
      find.byKey(const Key('login-server-field')),
      'http://',
    );
    await tester.pump();

    expect(find.textContaining('valid address'), findsOneWidget);
  });

  testWidgets('login page can open registration', (tester) async {
    await tester.pumpWidget(const MyApp());

    await tester.tap(find.text("Don't have an account? Create one"));
    await tester.pumpAndSettle();

    expect(find.text('Register'), findsNWidgets(2));
  });
}
